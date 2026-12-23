const PATHS = {
  left: <path d="m9.5 3.5-4.500 4.500 4.500 4.500" />,
  right: <path d="m6.500 3.500 4.500 4.500-4.500 4.500" />,
  down: <path d="m4 6.500 4 4 4-4" />,
  plus: <path d="M8 3.500v9M3.500 8h9" />,
  close: <path d="m4.500 4.500 7 7m0-7-7 7" />,
  check: <path d="m3.500 8.500 3 3 6-7" />,
  more: <path d="M3.500 8h.01M8 8h.01M12.500 8h.01" strokeWidth="2.200" />,
  sidebar: <><rect x="2.500" y="3" width="11" height="10" rx="2" /><path d="M6.500 3v10" /></>,
  repeat: <path d="M3.500 7V6a1.800 1.800 0 0 1 1.800-1.800h7L10.500 2.500m2 6.500v1a1.800 1.800 0 0 1-1.800 1.800h-7l1.800 1.700" />,
  pin: <><path d="M8 14s4.500-4 4.500-7.300a4.500 4.500 0 0 0-9 0C3.500 10 8 14 8 14Z" /><circle cx="8" cy="6.700" r="1.500" /></>,
  trash: <path d="M3.500 4.500h9M6.500 4.500V3h3v1.500m1.800 0-.5 8.500H5.200l-.5-8.500" />,
}

export function Icon({ name }: { name: keyof typeof PATHS }) {
  return (
    <svg viewBox="0 0 16 16" className="size-4 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {PATHS[name]}
    </svg>
  )
}
