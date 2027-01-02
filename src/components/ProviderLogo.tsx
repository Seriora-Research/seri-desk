import { Cpu, Terminal } from "lucide-react";
import { useId } from "react";
import type { CredentialKind } from "../bindings/tauri";

export type ProviderLogoKind =
  | "openai"
  | "xai"
  | "anthropic"
  | "google"
  | "antigravity-acp"
  | "gemini-acp"
  | "kiro-acp"
  | "qwen-acp"
  | "opencode-acp"
  | "claude-cli"
  | "custom-acp"
  | "openrouter"
  | "vercel"
  | "groq"
  | "local"
  | "generic";

export function resolveProviderLogoKind(
  providerId: string,
  credentialKind: CredentialKind,
): ProviderLogoKind {
  if (credentialKind === "local") {
    return "local";
  }
  if (providerId.startsWith("custom-acp:")) {
    return "custom-acp";
  }
  switch (providerId) {
    case "openai":
    case "codex-app-server":
      return "openai";
    case "xai":
    case "grok-acp":
      return "xai";
    case "anthropic":
    case "google":
    case "antigravity-acp":
    case "gemini-acp":
    case "kiro-acp":
    case "qwen-acp":
    case "opencode-acp":
    case "claude-cli":
    case "openrouter":
    case "vercel":
    case "groq":
      return providerId;
    default:
      return "generic";
  }
}

export interface ProviderLogoProps {
  providerId: string;
  credentialKind: CredentialKind;
  className?: string;
}

const GEMINI_PATH =
  "M20.616 10.835a14.147 14.147 0 01-4.45-3.001 14.111 14.111 0 01-3.678-6.452.503.503 0 00-.975 0 14.134 14.134 0 01-3.679 6.452 14.155 14.155 0 01-4.45 3.001c-.65.28-1.318.505-2.002.678a.502.502 0 000 .975c.684.172 1.35.397 2.002.677a14.147 14.147 0 014.45 3.001 14.112 14.112 0 013.679 6.453.502.502 0 00.975 0c.172-.685.397-1.351.677-2.003a14.145 14.145 0 013.001-4.45 14.113 14.113 0 016.453-3.678.503.503 0 000-.975 13.245 13.245 0 01-2.003-.678z";

export function ProviderLogo({
  providerId,
  credentialKind,
  className = "h-3.5 w-3.5 shrink-0",
}: ProviderLogoProps) {
  const kind = resolveProviderLogoKind(providerId, credentialKind);
  const uid = useId();

  switch (kind) {
    case "openai":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          data-provider-logo="openai"
          className={`${className} text-[var(--ds-text-primary)]`}
        >
          <path d="M22.282 9.821a5.985 5.985 0 0 0-.516-4.91 6.046 6.046 0 0 0-6.51-2.9A6.065 6.065 0 0 0 4.981 4.18a5.985 5.985 0 0 0-3.998 2.9 6.046 6.046 0 0 0 .743 7.097 5.98 5.98 0 0 0 .51 4.911 6.051 6.051 0 0 0 6.515 2.9A5.985 5.985 0 0 0 13.26 24a6.056 6.056 0 0 0 5.772-4.206 5.99 5.99 0 0 0 3.997-2.9 6.056 6.056 0 0 0-.747-7.073zM13.26 22.43a4.476 4.476 0 0 1-2.876-1.04l.141-.081 4.779-2.758a.795.795 0 0 0 .392-.681v-6.737l2.02 1.168a.071.071 0 0 1 .038.052v5.583a4.504 4.504 0 0 1-4.494 4.494zM3.6 18.304a4.47 4.47 0 0 1-.535-3.014l.142.085 4.783 2.759a.771.771 0 0 0 .78 0l5.843-3.369v2.332a.08.08 0 0 1-.033.062L9.74 19.95a4.5 4.5 0 0 1-6.14-1.646zM2.34 7.896a4.485 4.485 0 0 1 2.366-1.973V11.6a.766.766 0 0 0 .388.676l5.815 3.355-2.02 1.168a.076.076 0 0 1-.071 0l-4.83-2.786A4.504 4.504 0 0 1 2.34 7.872zm16.597 3.855l-5.833-3.387L15.119 7.2a.076.076 0 0 1 .071 0l4.83 2.791a4.494 4.494 0 0 1-.676 8.105v-5.678a.79.79 0 0 0-.407-.667zm2.01-3.023l-.141-.085-4.774-2.782a.776.776 0 0 0-.785 0L9.409 9.23V6.897a.066.066 0 0 1 .028-.061l4.83-2.787a4.5 4.5 0 0 1 6.68 4.66zm-12.64 4.135l-2.02-1.164a.08.08 0 0 1-.038-.057V6.075a4.5 4.5 0 0 1 7.375-3.453l-.142.08L8.704 5.46a.795.795 0 0 0-.393.681zm1.097-2.365l2.602-1.5 2.607 1.5v2.999l-2.597 1.5-2.607-1.5z" />
        </svg>
      );

    case "xai":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          fillRule="evenodd"
          aria-hidden="true"
          data-provider-logo="xai"
          className={`${className} text-[var(--ds-text-primary)]`}
        >
          <path d="M9.27 15.29l7.978-5.897c.391-.29.95-.177 1.137.272.98 2.369.542 5.215-1.41 7.169-1.951 1.954-4.667 2.382-7.149 1.406l-2.711 1.257c3.889 2.661 8.611 2.003 11.562-.953 2.341-2.344 3.066-5.539 2.388-8.42l.006.007c-.983-4.232.242-5.924 2.75-9.383.06-.082.12-.164.179-.248l-3.301 3.305v-.01L9.267 15.292M7.623 16.723c-2.792-2.67-2.31-6.801.071-9.184 1.761-1.763 4.647-2.483 7.166-1.425l2.705-1.25a7.808 7.808 0 00-1.829-1A8.975 8.975 0 005.984 5.83c-2.533 2.536-3.33 6.436-1.962 9.764 1.022 2.487-.653 4.246-2.34 6.022-.599.63-1.199 1.259-1.682 1.925l7.62-6.815" />
        </svg>
      );

    case "anthropic":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="anthropic"
          className={className}
        >
          <path
            d="M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z"
            fill="#D97757"
            fillRule="nonzero"
          />
        </svg>
      );

    case "google": {
      const g0 = `${uid}-g0`;
      const g1 = `${uid}-g1`;
      const g2 = `${uid}-g2`;
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="google"
          className={className}
        >
          <path d={GEMINI_PATH} fill="#3186FF" />
          <path d={GEMINI_PATH} fill={`url(#${g0})`} />
          <path d={GEMINI_PATH} fill={`url(#${g1})`} />
          <path d={GEMINI_PATH} fill={`url(#${g2})`} />
          <defs>
            <linearGradient gradientUnits="userSpaceOnUse" id={g0} x1="7" x2="11" y1="15.5" y2="12">
              <stop stopColor="#08B962" />
              <stop offset="1" stopColor="#08B962" stopOpacity="0" />
            </linearGradient>
            <linearGradient
              gradientUnits="userSpaceOnUse"
              id={g1}
              x1="8"
              x2="11.5"
              y1="5.5"
              y2="11"
            >
              <stop stopColor="#F94543" />
              <stop offset="1" stopColor="#F94543" stopOpacity="0" />
            </linearGradient>
            <linearGradient
              gradientUnits="userSpaceOnUse"
              id={g2}
              x1="3.5"
              x2="17.5"
              y1="13.5"
              y2="12"
            >
              <stop stopColor="#FABC12" />
              <stop offset="0.46" stopColor="#FABC12" stopOpacity="0" />
            </linearGradient>
          </defs>
        </svg>
      );
    }

    case "antigravity-acp": {
      const agGrad = `${uid}-ag`;
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="antigravity-acp"
          className={className}
        >
          <path
            d="M12 2.75 4.25 19.75c-.35.75.42 1.48 1.15 1.08l4.75-2.6c1.15-.63 2.55-.63 3.7 0l4.75 2.6c.73.4 1.5-.33 1.15-1.08L12 2.75Z"
            fill={`url(#${agGrad})`}
          />
          <defs>
            <linearGradient
              gradientUnits="userSpaceOnUse"
              id={agGrad}
              x1="4.5"
              y1="4"
              x2="19.5"
              y2="20"
            >
              <stop stopColor="#4285F4" />
              <stop offset="0.52" stopColor="#8B5CF6" />
              <stop offset="1" stopColor="#34A853" />
            </linearGradient>
          </defs>
        </svg>
      );
    }

    case "gemini-acp": {
      const gmGrad = `${uid}-gm`;
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="gemini-acp"
          className={className}
        >
          <path d={GEMINI_PATH} fill={`url(#${gmGrad})`} />
          <defs>
            <linearGradient
              gradientUnits="userSpaceOnUse"
              id={gmGrad}
              x1="3"
              y1="4"
              x2="21"
              y2="20"
            >
              <stop stopColor="#4285F4" />
              <stop offset="0.55" stopColor="#9B72CB" />
              <stop offset="1" stopColor="#D96570" />
            </linearGradient>
          </defs>
        </svg>
      );
    }

    case "kiro-acp":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="kiro-acp"
          className={className}
        >
          <path
            d="M12 2.5C7.3 2.5 4 5.9 4 10.6v8.2c0 .9 1.05 1.4 1.75.85l2.55-2c.65-.5 1.55-.5 2.2 0l.8.63c.42.33 1.02.33 1.44 0l.8-.63c.65-.5 1.55-.5 2.2 0l2.55 2c.7.55 1.71.05 1.71-.85v-8.2C20 5.9 16.7 2.5 12 2.5Z"
            fill="#9046FF"
          />
          <circle cx="9.6" cy="10.4" r="1.45" fill="#FFFFFF" />
          <circle cx="14.4" cy="10.4" r="1.45" fill="#FFFFFF" />
        </svg>
      );

    case "qwen-acp": {
      const qwGrad = `${uid}-qw`;
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="qwen-acp"
          className={className}
        >
          <path
            d="M12 2.2 20.5 7.1v9.8L12 21.8 3.5 16.9V7.1L12 2.2Z"
            stroke={`url(#${qwGrad})`}
            strokeWidth="2.1"
            strokeLinejoin="round"
          />
          <path d="M12 6.8 16.5 9.4v5.2L12 17.2 7.5 14.6V9.4L12 6.8Z" fill={`url(#${qwGrad})`} />
          <defs>
            <linearGradient
              gradientUnits="userSpaceOnUse"
              id={qwGrad}
              x1="4"
              y1="3"
              x2="20"
              y2="21"
            >
              <stop stopColor="#615CED" />
              <stop offset="1" stopColor="#3B82F6" />
            </linearGradient>
          </defs>
        </svg>
      );
    }

    case "opencode-acp":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="opencode-acp"
          className={`${className} text-[var(--ds-text-primary)]`}
        >
          <rect
            x="3.25"
            y="3.25"
            width="17.5"
            height="17.5"
            rx="3.5"
            stroke="currentColor"
            strokeWidth="2.1"
          />
          <rect x="8.25" y="8.25" width="7.5" height="7.5" rx="1.2" fill="currentColor" />
        </svg>
      );

    case "claude-cli":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="claude-cli"
          className={className}
        >
          <path
            d="M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z"
            fill="#D97757"
            fillRule="nonzero"
          />
        </svg>
      );

    case "custom-acp":
      return (
        <Terminal
          aria-hidden="true"
          data-provider-logo="custom-acp"
          className={`${className} text-[var(--ds-text-secondary)]`}
          strokeWidth={1.75}
        />
      );

    case "openrouter":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          data-provider-logo="openrouter"
          className={`${className} text-[var(--ds-text-primary)]`}
        >
          <path d="M16.778 1.844v1.919q-.569-.026-1.138-.032q-.708-.008-1.415.037c-1.93.126-4.023.728-6.149 2.237c-2.911 2.066-2.731 1.95-4.14 2.75c-.396.223-1.342.574-2.185.798c-.841.225-1.753.333-1.751.333v4.229s.768.108 1.61.333c.842.224 1.789.575 2.185.799c1.41.798 1.228.683 4.14 2.75c2.126 1.509 4.22 2.11 6.148 2.236c.88.058 1.716.041 2.555.005v1.918l7.222-4.168l-7.222-4.17v2.176c-.86.038-1.611.065-2.278.021c-1.364-.09-2.417-.357-3.979-1.465c-2.244-1.593-2.866-2.027-3.68-2.508c.889-.518 1.449-.906 3.822-2.59c1.56-1.109 2.614-1.377 3.978-1.466c.667-.044 1.418-.017 2.278.02v2.176L24 6.014Z" />
        </svg>
      );

    case "vercel":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          fillRule="evenodd"
          aria-hidden="true"
          data-provider-logo="vercel"
          className={`${className} text-[var(--ds-text-primary)]`}
        >
          <path d="M12 0l12 20.785H0L12 0z" />
        </svg>
      );

    case "groq":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          fillRule="evenodd"
          aria-hidden="true"
          data-provider-logo="groq"
          className={`${className} text-[#F55036]`}
        >
          <path d="M12.036 2c-3.853-.035-7 3-7.036 6.781-.035 3.782 3.055 6.872 6.908 6.907h2.42v-2.566h-2.292c-2.407.028-4.38-1.866-4.408-4.23-.029-2.362 1.901-4.298 4.308-4.326h.1c2.407 0 4.358 1.915 4.365 4.278v6.305c0 2.342-1.944 4.25-4.323 4.279a4.375 4.375 0 01-3.033-1.252l-1.851 1.818A7 7 0 0012.029 22h.092c3.803-.056 6.858-3.083 6.879-6.816v-6.5C18.907 4.963 15.817 2 12.036 2z" />
        </svg>
      );

    case "local":
      return (
        <Cpu
          aria-hidden="true"
          data-provider-logo="local"
          className={`${className} text-[var(--ds-text-secondary)]`}
          strokeWidth={1.75}
        />
      );

    default:
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="generic"
          className={`${className} text-[var(--ds-text-secondary)]`}
        >
          <circle cx="12" cy="12" r="7" stroke="currentColor" strokeWidth="2" />
        </svg>
      );
  }
}
