import { Cpu } from "lucide-react";
import { useId } from "react";
import type { CredentialKind } from "../bindings/tauri";

export type ProviderLogoKind =
  | "openai"
  | "xai"
  | "anthropic"
  | "google"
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
  switch (providerId) {
    case "openai":
    case "xai":
    case "anthropic":
    case "google":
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

export function ProviderLogo({
  providerId,
  credentialKind,
  className = "h-3.5 w-3.5 shrink-0",
}: ProviderLogoProps) {
  const kind = resolveProviderLogoKind(providerId, credentialKind);
  const gradientId = useId();

  switch (kind) {
    case "openai":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          data-provider-logo="openai"
          className={`${className} text-[#E4E4E7]`}
        >
          <path d="M22.282 9.821a5.985 5.985 0 0 0-.516-4.91 6.046 6.046 0 0 0-6.51-2.9A6.065 6.065 0 0 0 4.981 4.18a5.985 5.985 0 0 0-3.998 2.9 6.046 6.046 0 0 0 .743 7.097 5.98 5.98 0 0 0 .51 4.911 6.051 6.051 0 0 0 6.515 2.9A5.985 5.985 0 0 0 13.26 24a6.056 6.056 0 0 0 5.772-4.206 5.99 5.99 0 0 0 3.997-2.9 6.056 6.056 0 0 0-.747-7.073zM13.26 22.43a4.476 4.476 0 0 1-2.876-1.04l.141-.081 4.779-2.758a.795.795 0 0 0 .392-.681v-6.737l2.02 1.168a.071.071 0 0 1 .038.052v5.583a4.504 4.504 0 0 1-4.494 4.494zM3.6 18.304a4.47 4.47 0 0 1-.535-3.014l.142.085 4.783 2.759a.771.771 0 0 0 .78 0l5.843-3.369v2.332a.08.08 0 0 1-.033.062L9.74 19.95a4.5 4.5 0 0 1-6.14-1.646zM2.34 7.896a4.485 4.485 0 0 1 2.366-1.973V11.6a.766.766 0 0 0 .388.676l5.815 3.355-2.02 1.168a.076.076 0 0 1-.071 0l-4.83-2.786A4.504 4.504 0 0 1 2.34 7.872zm16.597 3.855l-5.833-3.387L15.119 7.2a.076.076 0 0 1 .071 0l4.83 2.791a4.494 4.494 0 0 1-.676 8.105v-5.678a.79.79 0 0 0-.407-.667zm2.01-3.023l-.141-.085-4.774-2.782a.776.776 0 0 0-.785 0L9.409 9.23V6.897a.066.066 0 0 1 .028-.061l4.83-2.787a4.5 4.5 0 0 1 6.68 4.66zm-12.64 4.135l-2.02-1.164a.08.08 0 0 1-.038-.057V6.075a4.5 4.5 0 0 1 7.375-3.453l-.142.08L8.704 5.46a.795.795 0 0 0-.393.681zm1.097-2.365l2.602-1.5 2.607 1.5v2.999l-2.597 1.5-2.607-1.5z" />
        </svg>
      );

    case "xai":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="xai"
          className={`${className} text-[#FAFAFA]`}
        >
          <path
            d="M17.4 7.1A7.4 7.4 0 1 0 19.3 13.4"
            stroke="currentColor"
            strokeWidth="2.3"
            strokeLinecap="round"
          />
          <path
            d="M20.5 3.5 9.2 14.8"
            stroke="currentColor"
            strokeWidth="2.4"
            strokeLinecap="round"
          />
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
          <g stroke="#D97757" strokeWidth="2" strokeLinecap="round">
            <line x1="12" y1="2.5" x2="12" y2="8.2" />
            <line x1="12" y1="15.8" x2="12" y2="21.5" />
            <line x1="2.5" y1="12" x2="8.2" y2="12" />
            <line x1="15.8" y1="12" x2="21.5" y2="12" />
            <line x1="5.3" y1="5.3" x2="9.3" y2="9.3" />
            <line x1="14.7" y1="14.7" x2="18.7" y2="18.7" />
            <line x1="18.7" y1="5.3" x2="14.7" y2="9.3" />
            <line x1="9.3" y1="14.7" x2="5.3" y2="18.7" />
          </g>
          <circle cx="12" cy="12" r="2.2" fill="#D97757" />
        </svg>
      );

    case "google":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="google"
          className={className}
        >
          <defs>
            <linearGradient
              id={gradientId}
              x1="3"
              y1="3"
              x2="21"
              y2="21"
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0%" stopColor="#4E8FF7" />
              <stop offset="100%" stopColor="#9B72CB" />
            </linearGradient>
          </defs>
          <path
            d="M12 2C12.4 7.8 16.2 11.6 22 12C16.2 12.4 12.4 16.2 12 22C11.6 16.2 7.8 12.4 2 12C7.8 11.6 11.6 7.8 12 2Z"
            fill={`url(#${gradientId})`}
          />
        </svg>
      );

    case "openrouter":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="openrouter"
          className={`${className} text-[#A78BFA]`}
        >
          <path
            d="M3 12h5.2c1.8 0 2.8-1.1 3.8-2.8l1.2-1.9c.7-1.1 1.6-1.5 3-1.5h4.3"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M17.5 3.3 20.8 5.8 17.5 8.3"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M8.2 12c1.8 0 2.8 1.1 3.8 2.8l1.2 1.9c.7 1.1 1.6 1.5 3 1.5h4.3"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M17.5 15.7 20.8 18.2 17.5 20.7"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    case "vercel":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          data-provider-logo="vercel"
          className={`${className} text-[#FAFAFA]`}
        >
          <path d="M12 3.2 22 20.5H2L12 3.2Z" />
        </svg>
      );

    case "groq":
      return (
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-provider-logo="groq"
          className={className}
        >
          <path
            d="M19.2 12a7.2 7.2 0 1 1-2.1-5.1M19.2 12v6.6a3.2 3.2 0 0 1-3.2 3.2h-4.5"
            stroke="#F97316"
            strokeWidth="2.3"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="12" cy="12" r="2.2" fill="#F97316" />
        </svg>
      );

    case "local":
      return (
        <Cpu
          aria-hidden="true"
          data-provider-logo="local"
          className={`${className} text-[#A1A1AA]`}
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
          className={`${className} text-[#A1A1AA]`}
        >
          <circle cx="12" cy="12" r="7" stroke="currentColor" strokeWidth="2" />
        </svg>
      );
  }
}
