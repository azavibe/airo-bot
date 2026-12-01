import React from 'react';
import {
  Kanban,
  Users,
  Contact,
  Receipt,
  Wallet,
  CalendarDays,
  Inbox,
  Megaphone,
  Video,
  Camera,
  Folder,
  ClipboardList,
  FileText,
  Star,
  ShoppingCart,
  Package,
  Truck,
  Wrench,
  Hammer,
  Home,
  Building2,
  Phone,
  Mail,
  MessageSquare,
  Heart,
  Briefcase,
  BarChart3,
  Target,
  Rocket,
  Sparkles,
  BookOpen,
  GraduationCap,
  Utensils,
  Scissors,
  Car,
  Plane,
  Globe,
  Music,
  Palette,
  Leaf,
  LayoutGrid,
} from 'lucide-react';
import type { OfficeApp } from '../types';

// How an app looks on the Apps page: an icon (or an emoji) on a coloured
// tile. Each app has a default from what it is; the owner can pick another
// (POST /api/offices/:id/app-look, kept in the office's `app_looks`). The
// names here match the server's list (office/csv_io.rs).

export const APP_ICONS: Record<string, React.FC<{ className?: string }>> = {
  kanban: Kanban,
  users: Users,
  contact: Contact,
  receipt: Receipt,
  wallet: Wallet,
  calendar: CalendarDays,
  inbox: Inbox,
  megaphone: Megaphone,
  video: Video,
  camera: Camera,
  folder: Folder,
  clipboard: ClipboardList,
  'file-text': FileText,
  star: Star,
  'shopping-cart': ShoppingCart,
  package: Package,
  truck: Truck,
  wrench: Wrench,
  hammer: Hammer,
  home: Home,
  building: Building2,
  phone: Phone,
  mail: Mail,
  message: MessageSquare,
  heart: Heart,
  briefcase: Briefcase,
  chart: BarChart3,
  target: Target,
  rocket: Rocket,
  sparkles: Sparkles,
  book: BookOpen,
  graduation: GraduationCap,
  utensils: Utensils,
  scissors: Scissors,
  car: Car,
  plane: Plane,
  globe: Globe,
  music: Music,
  palette: Palette,
  leaf: Leaf,
};

/** Tile colours: their own hues, the same in every theme. */
export const APP_COLORS: Record<string, string> = {
  slate: '#64748b',
  red: '#ef4444',
  orange: '#f97316',
  amber: '#f59e0b',
  lime: '#84cc16',
  green: '#22c55e',
  teal: '#14b8a6',
  sky: '#0ea5e9',
  blue: '#3b82f6',
  indigo: '#6366f1',
  violet: '#8b5cf6',
  pink: '#ec4899',
};

export interface AppLook {
  icon?: string;
  color?: string;
}

/** The look an app starts with, from what it is. */
const defaultLook = (slug: string, title = '', category = ''): Required<AppLook> => {
  const known: Record<string, Required<AppLook>> = {
    contacts: { icon: 'contact', color: 'sky' },
    'leads-pipeline': { icon: 'kanban', color: 'blue' },
    'social-video-studio': { icon: 'video', color: 'violet' },
    'invoices-cashflow': { icon: 'receipt', color: 'green' },
    'support-inbox': { icon: 'inbox', color: 'orange' },
    appointments: { icon: 'calendar', color: 'teal' },
    'projects-tasks': { icon: 'clipboard', color: 'indigo' },
    'quotes-proposals': { icon: 'file-text', color: 'amber' },
    'reviews-reputation': { icon: 'star', color: 'pink' },
  };
  const base = slug.replace(/-\d+$/, '');
  if (known[base]) return known[base];
  const text = `${title} ${category}`.toLowerCase();
  const guess: [RegExp, Required<AppLook>][] = [
    [/lead|crm|pipeline|deal|sales/, { icon: 'kanban', color: 'blue' }],
    [/invoice|finance|cash|pay|bill/, { icon: 'receipt', color: 'green' }],
    [/social|video|post|content|market/, { icon: 'megaphone', color: 'violet' }],
    [/support|ticket|inbox|help/, { icon: 'inbox', color: 'orange' }],
    [/book|appoint|calendar|schedul/, { icon: 'calendar', color: 'teal' }],
    [/project|task|job/, { icon: 'clipboard', color: 'indigo' }],
    [/quote|proposal|estimate/, { icon: 'file-text', color: 'amber' }],
    [/review|rating/, { icon: 'star', color: 'pink' }],
    [/order|store|shop|product/, { icon: 'shopping-cart', color: 'lime' }],
  ];
  return guess.find(([re]) => re.test(text))?.[1] ?? { icon: 'folder', color: 'slate' };
};

/** An app's look: the owner's choice where made, else its default. */
export const lookOf = (
  app: Pick<OfficeApp, 'slug' | 'title' | 'category'> | 'contacts',
  looks?: Record<string, AppLook> | null
): Required<AppLook> => {
  const slug = app === 'contacts' ? 'contacts' : app.slug;
  const base = app === 'contacts' ? defaultLook('contacts') : defaultLook(app.slug, app.title, app.category);
  const chosen = looks?.[slug] ?? {};
  return {
    icon: chosen.icon || base.icon,
    color: chosen.color && APP_COLORS[chosen.color] ? chosen.color : base.color,
  };
};

/** An emoji rather than an icon name. */
export const isEmoji = (icon: string) => !APP_ICONS[icon] && !/^[\x20-\x7e]*$/.test(icon);

/** The app's tile: its icon (or emoji) on its colour. */
export const AppIcon: React.FC<{ look: AppLook; size?: number; className?: string }> = ({ look, size = 40, className = '' }) => {
  const color = APP_COLORS[look.color ?? 'slate'] ?? APP_COLORS.slate;
  const Icon = (look.icon && APP_ICONS[look.icon]) || LayoutGrid;
  const emoji = look.icon && isEmoji(look.icon);
  return (
    <span
      aria-hidden="true"
      className={`flex-shrink-0 inline-flex items-center justify-center rounded-[28%] ${className}`}
      style={{
        width: size,
        height: size,
        background: `linear-gradient(145deg, ${color}, ${color}cc)`,
        boxShadow: `0 6px 16px -6px ${color}99, inset 0 1px 0 rgba(255,255,255,0.25)`,
        color: '#fff',
        fontSize: Math.round(size * 0.5),
        lineHeight: 1,
      }}
    >
      {emoji ? look.icon : <Icon className="w-[50%] h-[50%]" />}
    </span>
  );
};
