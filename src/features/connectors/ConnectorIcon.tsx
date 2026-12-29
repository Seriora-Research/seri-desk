import {
  Bell,
  BookOpen,
  Bug,
  GitBranch,
  Hash,
  Layers,
  Link2,
  MessageCircle,
  Send,
} from "lucide-react";

interface ConnectorIconProps {
  iconKey: string;
  className?: string;
}

export function ConnectorIcon({ iconKey, className = "h-4 w-4" }: ConnectorIconProps) {
  switch (iconKey) {
    case "linear":
      return <Layers className={className} strokeWidth={1.6} />;
    case "notion":
      return <BookOpen className={className} strokeWidth={1.6} />;
    case "github":
      return <GitBranch className={className} strokeWidth={1.6} />;
    case "sentry":
      return <Bug className={className} strokeWidth={1.6} />;
    case "slack":
      return <Hash className={className} strokeWidth={1.6} />;
    case "telegram":
      return <Send className={className} strokeWidth={1.6} />;
    case "whatsapp":
      return <MessageCircle className={className} strokeWidth={1.6} />;
    case "discord":
      return <Bell className={className} strokeWidth={1.6} />;
    default:
      return <Link2 className={className} strokeWidth={1.6} />;
  }
}
