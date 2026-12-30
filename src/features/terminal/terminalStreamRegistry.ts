import type { TerminalMeta_Serialize, TerminalStreamEvent_Deserialize } from "../../bindings/tauri";

const ACK_BATCH_BYTES = 64 * 1024;
const ACK_IDLE_FLUSH_MS = 25;

export interface TerminalStreamTransport {
  attach: (
    terminalId: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalStreamEvent_Deserialize) => void,
  ) => Promise<TerminalMeta_Serialize>;
  detach: (terminalId: string) => Promise<void>;
  ack: (terminalId: string, seq: number, ackedBytes: number) => Promise<void>;
}

export interface TerminalStreamConsumer {
  onSnapshot: (ansi: string, droppedBytes: number) => void;
  onData: (chunk: string | Uint8Array) => void;
  onClosed: (exitCode: number | null) => void;
}

function decodeBase64Bytes(dataB64: string): Uint8Array {
  const binary = atob(dataB64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

/**
 * Non-reactive imperative stream bridge for the single active xterm viewport.
 * Writes PTY chunks directly to xterm and batches 64 KiB flow-control ACKs
 * without triggering React or Zustand re-renders.
 */
export class TerminalStreamSession {
  private activeId: string | null = null;
  private generation = 0;
  private pendingAckBytes = 0;
  private lastSeq = 0;
  private ackTimer: number | null = null;
  private readonly transport: TerminalStreamTransport;

  constructor(transport: TerminalStreamTransport) {
    this.transport = transport;
  }

  get currentTerminalId(): string | null {
    return this.activeId;
  }

  async attach(
    terminalId: string,
    cols: number,
    rows: number,
    consumer: TerminalStreamConsumer,
  ): Promise<TerminalMeta_Serialize | null> {
    await this.detach();

    const gen = ++this.generation;
    this.activeId = terminalId;
    this.pendingAckBytes = 0;
    this.lastSeq = 0;

    const meta = await this.transport.attach(terminalId, cols, rows, (event) => {
      if (this.generation !== gen || this.activeId !== terminalId) {
        return;
      }
      switch (event.kind) {
        case "snapshot": {
          this.lastSeq = event.seq;
          consumer.onSnapshot(event.ansi, event.dropped_bytes);
          break;
        }
        case "deltaUtf8": {
          this.lastSeq = event.seq;
          consumer.onData(event.data);
          this.recordBytesAndMaybeAck(terminalId, gen, event.byte_len);
          break;
        }
        case "deltaB64": {
          this.lastSeq = event.seq;
          try {
            consumer.onData(decodeBase64Bytes(event.data_b64));
          } catch {
            // Skip malformed frame if base64 decoding fails.
          }
          this.recordBytesAndMaybeAck(terminalId, gen, event.byte_len);
          break;
        }
        case "closed": {
          this.flushAck(terminalId, gen);
          consumer.onClosed(event.exit_code ?? null);
          break;
        }
      }
    });

    if (this.generation !== gen) {
      void this.transport.detach(terminalId).catch(() => {});
      return null;
    }
    return meta;
  }

  async detach(): Promise<void> {
    const prevId = this.activeId;
    const prevGen = this.generation;
    this.generation += 1;
    this.activeId = null;
    this.clearAckTimer();
    if (prevId) {
      this.flushAck(prevId, prevGen);
      await this.transport.detach(prevId).catch(() => {});
    }
  }

  dispose(): void {
    void this.detach();
  }

  private recordBytesAndMaybeAck(terminalId: string, gen: number, byteLen: number): void {
    if (byteLen <= 0) return;
    this.pendingAckBytes += byteLen;
    if (this.pendingAckBytes >= ACK_BATCH_BYTES) {
      this.flushAck(terminalId, gen);
      return;
    }
    if (this.ackTimer === null && typeof window !== "undefined") {
      this.ackTimer = window.setTimeout(() => {
        this.ackTimer = null;
        this.flushAck(terminalId, gen);
      }, ACK_IDLE_FLUSH_MS);
    }
  }

  private flushAck(terminalId: string, gen: number): void {
    this.clearAckTimer();
    if (this.pendingAckBytes <= 0) return;
    const bytes = this.pendingAckBytes;
    const seq = this.lastSeq;
    this.pendingAckBytes = 0;
    if (this.generation !== gen && this.activeId !== null) {
      return;
    }
    void this.transport.ack(terminalId, seq, bytes).catch(() => {});
  }

  private clearAckTimer(): void {
    if (this.ackTimer !== null && typeof window !== "undefined") {
      window.clearTimeout(this.ackTimer);
      this.ackTimer = null;
    }
  }
}
