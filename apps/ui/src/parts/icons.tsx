const PATHS = {
  left: <path d="m9.5 3.5-4.500 4.500 4.500 4.500" />,
  right: <path d="m6.500 3.500 4.500 4.500-4.500 4.500" />,
  down: <path d="m4 6.500 4 4 4-4" />,
  plus: <path d="M8 3.500v9M3.500 8h9" />,
  close: <path d="m4.500 4.500 7 7m0-7-7 7" />,
  question: <path d="M5.800 6a2.200 2.200 0 1 1 3.200 2c-.700.400-1 .800-1 1.500M8 12h.010" />,
  mail: <><rect x="2" y="3.500" width="12" height="9" rx="1.800" /><path d="m2.500 5 5.500 4 5.500-4" /></>,
  check: <path d="m3.500 8.500 3 3 6-7" />,
  more: <path d="M3.500 8h.01M8 8h.01M12.500 8h.01" strokeWidth="2.200" />,
  sidebar: <><rect x="2.500" y="3" width="11" height="10" rx="2" /><path d="M6.500 3v10" /></>,
  repeat: <path d="M3.500 7V6a1.800 1.800 0 0 1 1.800-1.800h7L10.500 2.500m2 6.500v1a1.800 1.800 0 0 1-1.800 1.800h-7l1.800 1.700" />,
  pin: <><path d="M8 14s4.500-4 4.500-7.300a4.500 4.500 0 0 0-9 0C3.500 10 8 14 8 14Z" /><circle cx="8" cy="6.700" r="1.500" /></>,
  bell: <path d="M8 2.500a3.700 3.700 0 0 0-3.700 3.700c0 3.300-1.300 4.300-1.300 4.300h10s-1.300-1-1.300-4.300A3.700 3.700 0 0 0 8 2.500ZM6.800 13a1.400 1.400 0 0 0 2.400 0" />,
  video: <><rect x="2" y="4.500" width="8" height="7" rx="1.800" /><path d="m10 7.300 4-2v5.400l-4-2" /></>,
  search: <><circle cx="7" cy="7" r="4" /><path d="m10 10 3.500 3.500" /></>,
  settings: <><path d="M2.500 5h6m4 0h1M2.500 11h1m4 0h6" /><circle cx="10.500" cy="5" r="1.800" /><circle cx="5.500" cy="11" r="1.800" /></>,
  calendar: <><rect x="2.500" y="3.500" width="11" height="10" rx="2" /><path d="M2.500 6.800h11M5.500 2v2.500M10.500 2v2.500" /></>,
  undo: <path d="M5.500 3 3 5.500 5.500 8M3 5.500h6.500a3.500 3.500 0 0 1 0 7H6" />,
  quit: <path d="M6.500 3H4.300A1.300 1.300 0 0 0 3 4.300v7.400A1.300 1.300 0 0 0 4.300 13h2.200M10 5l3 3-3 3m3-3H6.500" />,
  edit: <path d="m10.500 3.200 2.300 2.300L6 12.300l-3 .700.700-3 6.800-6.800Z" />,
  notes: <path d="M3 4.500h10M3 8h10M3 11.500h6" />,
  keyboard: <><rect x="1.800" y="4" width="12.400" height="8" rx="1.800" /><path d="M4.500 6.800h.01M7 6.800h.01M9.500 6.800h.01M11.800 6.800h.01M5.500 9.500h5" /></>,
  lock: <><rect x="3.500" y="7" width="9" height="6.500" rx="1.500" /><path d="M5.500 7V5.300a2.500 2.500 0 0 1 5 0V7" /></>,
  copy: <><rect x="5.500" y="5.500" width="8" height="8" rx="1.800" /><path d="M3.800 10.500a1.300 1.300 0 0 1-1.300-1.300V4.300a1.800 1.800 0 0 1 1.800-1.800h4.900a1.300 1.300 0 0 1 1.300 1.300" /></>,
  paste: <><path d="M6 3.500H4.500A1.500 1.500 0 0 0 3 5v7a1.500 1.500 0 0 0 1.500 1.500h7A1.500 1.500 0 0 0 13 12V5a1.500 1.500 0 0 0-1.500-1.500H10" /><rect x="6" y="2" width="4" height="3" rx="1" /></>,
  clock: <><circle cx="8" cy="8" r="5.500" /><path d="M8 5v3.200l2 1.300" /></>,
  tasks: <><circle cx="8" cy="8" r="5.500" /><path d="m5.700 8.200 1.700 1.700 3-3.500" /></>,
  zone: <><circle cx="8" cy="8" r="5.500" /><path d="M2.500 8h11M8 2.500c3.500 3.300 3.500 7.700 0 11-3.500-3.300-3.500-7.700 0-11Z" /></>,
  user: <><circle cx="8" cy="5.500" r="2.700" /><path d="M3 13.500a5 5 0 0 1 10 0" /></>,
  cloud: <path d="M5 12.500a2.800 2.800 0 0 1-.300-5.600 3.600 3.600 0 0 1 6.900-.600 3.100 3.100 0 0 1-.400 6.200H5Z" />,
  apps: <><rect x="2.500" y="2.500" width="4.500" height="4.500" rx="1.300" /><rect x="9" y="2.500" width="4.500" height="4.500" rx="1.300" /><rect x="2.500" y="9" width="4.500" height="4.500" rx="1.300" /><path d="M11.300 9v4.500M9 11.300h4.500" /></>,
  people: <><circle cx="6" cy="6" r="2.300" /><path d="M2 13a4 4 0 0 1 8 0M10.300 4a2.200 2.200 0 0 1 0 4M12 9.800a4 4 0 0 1 2 3.200" /></>,
  trash: <path d="M3.500 4.500h9M6.500 4.500V3h3v1.500m1.800 0-.5 8.500H5.200l-.5-8.500" />,
}

export type IconName = keyof typeof PATHS
export function Icon({ name }: { name: IconName }) {
  return (
    <svg viewBox="0 0 16 16" className="size-4 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {PATHS[name]}
    </svg>
  )
}
