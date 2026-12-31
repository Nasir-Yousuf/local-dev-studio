import { Moon, Settings as SettingsIcon, Sun } from "lucide-react";
import type { ThemeMode } from "../../hooks/useTheme";
import type { AppSettings } from "../../types/ipc";
import { stripVerbatimPath } from "../../utils/format";

interface SettingsViewProps {
  themeMode: ThemeMode;
  onChangeTheme: (mode: ThemeMode) => void;
  userName: string;
  onChangeUserName: (name: string) => void;
  draftSettings: AppSettings | null;
  onChangeDraft: (next: AppSettings) => void;
  onSaveSettings: (e: React.FormEvent) => void;
  bridgeAvailable?: boolean;
  checkingUpdates?: boolean;
  onCheckUpdates?: () => void;
  showTechnicalDetails?: boolean;
  onChangeShowTechnicalDetails?: (next: boolean) => void;
}

export function SettingsView({
  themeMode,
  onChangeTheme,
  userName,
  onChangeUserName,
  draftSettings,
  onChangeDraft,
  onSaveSettings,
  bridgeAvailable = false,
  checkingUpdates = false,
  onCheckUpdates,
  showTechnicalDetails = false,
  onChangeShowTechnicalDetails,
}: SettingsViewProps) {
  return (
    <div className="space-y-4">
      <div className="max-w-xl space-y-4">
        <div className="glass-card rounded-2xl p-5 text-xs">
          <div className="mb-3 text-sm font-semibold text-slate-900 dark:text-white">
            Appearance (Day / Night Mode)
          </div>
          <div className="grid grid-cols-3 gap-2">
            {(
              [
                {
                  id: "light",
                  label: "Day Mode",
                  desc: "Fluent Light",
                  icon: <Sun className="h-4 w-4 text-amber-500" />,
                },
                {
                  id: "dark",
                  label: "Night Mode",
                  desc: "Fluent Dark",
                  icon: <Moon className="h-4 w-4 text-indigo-400" />,
                },
                {
                  id: "system",
                  label: "Auto System",
                  desc: "Follow OS",
                  icon: <SettingsIcon className="h-4 w-4 text-slate-400" />,
                },
              ] as const
            ).map((opt) => {
              const selected = themeMode === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => onChangeTheme(opt.id)}
                  className={`flex flex-col items-start gap-1 rounded-xl border p-3 text-left transition cursor-pointer ${
                    selected
                      ? "border-blue-500/60 bg-blue-500/10 text-slate-900 shadow-sm dark:border-cyan-400/50 dark:bg-cyan-500/15 dark:text-white"
                      : "border-slate-900/10 bg-white/60 text-slate-700 hover:border-slate-900/20 dark:border-white/10 dark:bg-slate-900/40 dark:text-slate-300 dark:hover:border-white/20"
                  }`}
                >
                  {opt.icon}
                  <span className="font-semibold">{opt.label}</span>
                  <span className="text-[10.5px] text-slate-500 dark:text-slate-400">
                    {opt.desc}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="glass-card rounded-2xl p-5 text-xs">
          <div className="mb-3 text-sm font-semibold text-slate-900 dark:text-white">
            Profile
          </div>
          <label
            className="mb-1.5 block font-medium text-slate-700 dark:text-slate-300"
            htmlFor="display_name"
          >
            Greeting Name
          </label>
          <input
            id="display_name"
            type="text"
            value={userName}
            onChange={(e) => {
              onChangeUserName(e.target.value);
              try {
                localStorage.setItem("localdev.displayName", e.target.value || "Developer");
              } catch {
                /* ignore storage errors */
              }
            }}
            placeholder="Your name"
            className="w-full rounded-xl border px-3 py-2 text-xs"
          />
          <p className="mt-1.5 text-[11px] text-slate-500 dark:text-slate-400">
            Shown on your workspace profile.
          </p>
        </div>

        {!draftSettings && (
          <div className="glass-card rounded-2xl p-4 text-xs text-slate-500 dark:text-slate-400">
            Runtime path and port settings are available when running inside the LocalDev Studio desktop shell.
          </div>
        )}
      </div>

      {draftSettings && (
        <form
          onSubmit={onSaveSettings}
          className="max-w-lg space-y-3 rounded border border-slate-200 bg-white p-4 text-xs dark:border-slate-800 dark:bg-slate-900"
        >
          <div>
            <label className="mb-1 block font-medium" htmlFor="data_root">
              User Data Root (never deleted on uninstall)
            </label>
            <input
              id="data_root"
              type="text"
              value={stripVerbatimPath(draftSettings.data_root)}
              onChange={(e) =>
                onChangeDraft({ ...draftSettings, data_root: e.target.value })
              }
              className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>

          <div className="grid grid-cols-3 gap-2">
            <div>
              <label className="mb-1 block font-medium" htmlFor="bind_address">
                Bind Address
              </label>
              <input
                id="bind_address"
                type="text"
                value={draftSettings.bind_address}
                onChange={(e) =>
                  onChangeDraft({ ...draftSettings, bind_address: e.target.value })
                }
                className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block font-medium" htmlFor="apache_port">
                Apache Port
              </label>
              <input
                id="apache_port"
                type="number"
                min={1}
                max={65535}
                value={draftSettings.apache_port}
                onChange={(e) =>
                  onChangeDraft({ ...draftSettings, apache_port: Number(e.target.value) })
                }
                className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block font-medium" htmlFor="mysql_port">
                MySQL Port
              </label>
              <input
                id="mysql_port"
                type="number"
                min={1}
                max={65535}
                value={draftSettings.mysql_port}
                onChange={(e) =>
                  onChangeDraft({ ...draftSettings, mysql_port: Number(e.target.value) })
                }
                className="w-full rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>

          <div>
            <label className="mb-1 block font-medium" htmlFor="mysql_timeout">
              MySQL Graceful Shutdown Timeout (seconds)
            </label>
            <input
              id="mysql_timeout"
              type="number"
              min={10}
              max={300}
              value={draftSettings.graceful_mysql_timeout_secs}
              onChange={(e) =>
                onChangeDraft({
                  ...draftSettings,
                  graceful_mysql_timeout_secs: Number(e.target.value),
                })
              }
              className="w-32 rounded border border-slate-300 px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>

          <div className="pt-1">
            <button
              type="submit"
              className="btn-gradient-primary rounded-xl px-4 py-2 text-xs font-semibold text-white cursor-pointer"
            >
              Save Settings
            </button>
          </div>
        </form>
      )}

      {onChangeShowTechnicalDetails && (
        <div className="glass-card max-w-xl rounded-2xl p-5 text-xs">
          <div className="flex items-center justify-between gap-4">
            <div>
              <div className="text-sm font-semibold text-slate-900 dark:text-white">
                Show Technical Details
              </div>
              <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                Off by default (Simple Mode). Enable to reveal binary paths, PIDs, SHA-256 digests,
                and developer source-build checks.
              </p>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={showTechnicalDetails}
              aria-label="Show Technical Details"
              onClick={() => onChangeShowTechnicalDetails(!showTechnicalDetails)}
              className={`ld-switch ${showTechnicalDetails ? "ld-switch-on" : "ld-switch-off"}`}
            >
              <span
                className={`ld-switch-thumb ${showTechnicalDetails ? "translate-x-[16px]" : "translate-x-0"}`}
              />
            </button>
          </div>
        </div>
      )}

      {onCheckUpdates && (
        <div className="glass-card max-w-xl rounded-2xl p-5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="text-sm font-semibold text-slate-900 dark:text-white">
                Runtime Updates
              </div>
              <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                Check official vendor feeds for newer patch releases (read-only; never auto-installs).
              </p>
            </div>
            <button
              type="button"
              disabled={!bridgeAvailable || checkingUpdates}
              onClick={onCheckUpdates}
              className="ld-btn"
            >
              {checkingUpdates ? "Checking…" : "Check Updates"}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
