import type { ReactNode } from "react";

interface PageBannerProps {
  icon: ReactNode;
  iconGradient?: string;
  title: string;
  subtitle: string;
  badge?: string;
  actions?: ReactNode;
}

export function PageBanner({
  icon,
  iconGradient = "from-sky-500 to-indigo-600",
  title,
  subtitle,
  badge,
  actions,
}: PageBannerProps) {
  return (
    <div className="page-banner relative flex flex-wrap items-center justify-between gap-4 overflow-hidden rounded-2xl px-5 py-4 backdrop-blur-md">
      <div className="flex min-w-0 items-center gap-3.5">
        <div
          className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl bg-gradient-to-br ${iconGradient} text-white shadow-lg`}
        >
          {icon}
        </div>
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="truncate text-[18px] font-bold tracking-tight text-slate-900 dark:text-white">
              {title}
            </h2>
            {badge && (
              <span className="rounded-full border border-sky-500/25 bg-sky-500/10 px-2.5 py-0.5 text-[10.5px] font-semibold text-sky-700 dark:border-cyan-400/25 dark:bg-cyan-500/10 dark:text-cyan-300">
                {badge}
              </span>
            )}
          </div>
          <p className="mt-0.5 truncate text-[12px] text-slate-600 dark:text-slate-300/90">
            {subtitle}
          </p>
        </div>
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}
