const FENCED_CODE_START_RE = /^\s{0,3}(```|~~~)/;
const DANGLING_LINK_RE = /!?\[([^\]]*)\]\([^)\n]*$/;

interface InlineScanState {
  openBacktickLen: number;
  openBold: boolean;
  openStrike: boolean;
}

function scanInlineState(text: string): InlineScanState {
  let openBacktickLen = 0;
  let openBold = false;
  let openStrike = false;

  let i = 0;
  while (i < text.length) {
    const ch = text[i];

    if (ch === "\\" && openBacktickLen === 0 && i + 1 < text.length) {
      i += 2;
      continue;
    }

    if (ch === "`") {
      let run = 1;
      while (i + run < text.length && text[i + run] === "`") {
        run += 1;
      }
      if (openBacktickLen === 0) {
        openBacktickLen = run;
      } else if (run === openBacktickLen) {
        openBacktickLen = 0;
      }
      i += run;
      continue;
    }

    if (openBacktickLen === 0) {
      if (ch === "*" && text[i + 1] === "*") {
        openBold = !openBold;
        i += 2;
        continue;
      }
      if (ch === "~" && text[i + 1] === "~") {
        openStrike = !openStrike;
        i += 2;
        continue;
      }
    }

    i += 1;
  }

  return { openBacktickLen, openBold, openStrike };
}

export function healIncompleteMarkdownBlock(block: string): string {
  if (!block || FENCED_CODE_START_RE.test(block)) {
    return block;
  }

  let healed = block;
  let state = scanInlineState(healed);

  if (state.openBacktickLen > 0) {
    const fence = "`".repeat(state.openBacktickLen);
    if (healed.endsWith(fence)) {
      healed = healed.slice(0, -fence.length);
    } else {
      healed += fence;
    }
    state = scanInlineState(healed);
  }

  if (state.openBacktickLen === 0) {
    const linkMatch = DANGLING_LINK_RE.exec(healed);
    if (linkMatch) {
      const label = linkMatch[1] ?? "";
      healed = `${healed.slice(0, linkMatch.index)}${label}`;
      state = scanInlineState(healed);
    }
  }

  if (state.openStrike) {
    if (healed.endsWith("~~")) {
      healed = healed.slice(0, -2);
    } else if (healed.endsWith("~")) {
      healed += "~";
    } else {
      healed += "~~";
    }
  }

  if (state.openBold) {
    if (healed.endsWith("**")) {
      healed = healed.slice(0, -2);
    } else if (healed.endsWith("*")) {
      healed += "*";
    } else {
      healed += "**";
    }
  }

  if (state.openBacktickLen === 0 && /(?:^|\s)\*$/.test(healed)) {
    healed = healed.slice(0, -1);
  }

  return healed;
}
