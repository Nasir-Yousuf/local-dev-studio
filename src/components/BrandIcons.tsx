export function LocalDevLogoMark({ className = "h-7 w-7" }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" fill="none" className={className} aria-hidden="true">
      <rect width="32" height="32" rx="7" fill="#2563eb" />
      <rect x="6" y="7" width="20" height="18" rx="3" fill="#3b82f6" />
      <path d="M9.5 13L13 16L9.5 19" stroke="#ffffff" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
      <path d="M15.5 19H21.5" stroke="#bfdbfe" strokeWidth="2.1" strokeLinecap="round" />
    </svg>
  );
}

export function LaravelMark({ className = "h-4 w-4" }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
      <path
        d="M4.5 5.8L8.2 3.8L11.8 5.8V13.4L15.5 11.4L19.5 13.6L15.5 15.8V19.2L8.2 21.8L4.5 19.6V5.8Z"
        stroke="#ef4444"
        strokeWidth="1.5"
        strokeLinejoin="round"
        opacity="0.88"
      />
      <path d="M4.5 5.8L8.2 7.8L11.8 5.8M8.2 7.8V21.8M15.5 11.4V15.8" stroke="#ef4444" strokeWidth="1.3" strokeLinejoin="round" opacity="0.72" />
    </svg>
  );
}

export function PhpBadgeIcon({ className = "h-5 w-7" }: { className?: string }) {
  return (
    <svg viewBox="0 0 36 22" fill="none" className={className} aria-hidden="true">
      <text
        x="1"
        y="16"
        className="fill-slate-600 dark:fill-slate-300"
        fontSize="14"
        fontWeight="700"
        fontStyle="italic"
        fontFamily="Segoe UI, system-ui, sans-serif"
      >
        php
      </text>
    </svg>
  );
}

export function ComposerBoxIcon({ className = "h-4 w-4" }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
      <path d="M12 2.5L20.5 7.2L12 12L3.5 7.2L12 2.5Z" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
      <path d="M3.5 7.2V16.8L12 21.5L20.5 16.8V7.2M12 12V21.5" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
    </svg>
  );
}

export function MysqlDolphinIcon({ className = "h-5 w-5" }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
      <ellipse cx="12" cy="6" rx="7.5" ry="2.8" stroke="currentColor" strokeWidth="1.6" />
      <path d="M4.5 6V12C4.5 13.55 7.86 14.8 12 14.8C16.14 14.8 19.5 13.55 19.5 12V6" stroke="currentColor" strokeWidth="1.6" />
      <path d="M4.5 12V18C4.5 19.55 7.86 20.8 12 20.8C16.14 20.8 19.5 19.55 19.5 18V12" stroke="currentColor" strokeWidth="1.6" />
    </svg>
  );
}

export function ApacheFeatherIcon({ className = "h-4 w-4" }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
      <path
        d="M5 20C6.5 15 9.2 9.5 13.8 4.8C16 2.8 18 2.2 19.2 2.5C19 5 17.8 8.2 15.8 11.2C13.8 14.2 11.2 16.8 8.5 18.2L5 20Z"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinejoin="round"
      />
      <path d="M5 20L15.8 6.8" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" opacity="0.65" />
    </svg>
  );
}
