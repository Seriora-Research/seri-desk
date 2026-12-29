import {
  BarChart3,
  Bell,
  BookOpen,
  Bug,
  Cloud,
  Database,
  GitBranch,
  Hash,
  Kanban,
  Layers,
  Link2,
  Mail,
  MessageCircle,
  PenTool,
  Send,
  Triangle,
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
    case "vercel":
      return <Triangle className={className} strokeWidth={1.6} />;
    case "cloudflare":
      return <Cloud className={className} strokeWidth={1.6} />;
    case "supabase":
      return <Database className={className} strokeWidth={1.6} />;
    case "posthog":
      return <BarChart3 className={className} strokeWidth={1.6} />;
    case "figma":
      return <PenTool className={className} strokeWidth={1.6} />;
    case "atlassian":
      return <Kanban className={className} strokeWidth={1.6} />;
    case "google-workspace":
      return <Mail className={className} strokeWidth={1.6} />;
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
