import { useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { hasTauriBridge } from "../../api/client";
import { importMysqlSqlFile } from "../../api/tools";
import { ErrorExplainerButton } from "../../components/ErrorExplainerButton";
import { formatError, stripVerbatimPath } from "../../utils/format";
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  Database,
  ExternalLink,
  FileText,
  Lock,
  Play,
  Plus,
  Square,
  Trash2,
  XCircle,
} from "lucide-react";
import type {
  BackupRecord,
  DatabaseInfo,
  MysqlIdentityProbe,
  MysqlInstallation,
  MysqlInstanceSummary,
  MysqlLogResult,
  MysqlOverview,
  MysqlState,
  MysqlUserInfo,
  PhpMyAdminStatus,
} from "../../types/ipc";

interface MysqlManagerSectionProps {
  overview: MysqlOverview | null;
  phpMyAdmin?: PhpMyAdminStatus | null;
  probe: MysqlIdentityProbe | null;
  databases: DatabaseInfo[];
  users: MysqlUserInfo[];
  backups: BackupRecord[];
  logs: MysqlLogResult | null;
  busy: boolean;
  onOpenOfficialUrl: (label: string, url: string) => void;
  onSetActiveRuntime: (runtimeId: string | null) => void;
  onCreateInstance: (runtimeId: string, instanceId: string, port: number) => void;
  onQuickSetup?: (runtimeId: string) => void;
  onInstallPhpMyAdmin?: () => void;
  onOpenPhpMyAdmin?: () => void;
  onStopPhpMyAdmin?: () => void;
  onRequestInitialize: (inst: MysqlInstanceSummary) => void;
  onStart: (instanceId: string) => void;
  onStop: (instanceId: string) => void;
  onTestConnection: (instanceId: string) => void;
  onLoadMetadata: (instanceId: string) => void;
  onCreateDatabase: (instanceId: string, dbName: string) => void;
  onRequestDropDatabase: (instanceId: string, dbName: string) => void;
  onCreateUser: (instanceId: string, username: string, host: string, password: string) => void;
  onGrantDatabase: (instanceId: string, username: string, host: string, dbName: string) => void;
  onUpdateUserPassword: (
    instanceId: string,
    username: string,
    host: string,
    newPassword: string,
  ) => void;
  onRequestDeleteUser: (instanceId: string, username: string, host: string) => void;
  onCreateBackup: (instanceId: string, dbName: string | null) => void;
  onRequestRestoreBackup: (instanceId: string, backup: BackupRecord) => void;
  onLoadLogs: (instanceId: string) => void;
}

const MAX_MYSQL_USERNAME_LEN = 32;
const MYSQL_IDENTIFIER_RE = /^[A-Za-z0-9_]+$/;

function StateBadge({ state }: { state: MysqlState }) {
  const cls =
    state === "Healthy" || state === "Installed" || state === "Configured"
      ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
      : state === "Running" || state === "Starting" || state === "Stopping"
        ? "bg-sky-50 text-sky-700 dark:bg-sky-950/60 dark:text-sky-300"
        : state === "Degraded" || state === "Crashed" || state === "Failed"
          ? "bg-red-50 text-red-700 dark:bg-red-950/60 dark:text-red-300"
          : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300";
  return (
    <span className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${cls}`}>{state}</span>
  );
}

function InstallCard({
  item,
  isActive,
  busy,
  onSetActive,
}: {
  item: MysqlInstallation;
  isActive: boolean;
  busy: boolean;
  onSetActive: (id: string | null) => void;
}) {
  const isMaria = item.info.engine === "maria_db_unsupported";
  return (
    <div className="px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="font-medium">
            {isMaria ? "MariaDB" : "MySQL"} {item.info.version.raw}
          </span>
          <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
            {item.info.arch}
          </code>
          {item.info.version.is_lts && (
            <span className="rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
              LTS
            </span>
          )}
          <StateBadge state={item.state} />
          {!item.info.is_managed && (
            <span className="inline-flex items-center gap-1 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
              <Lock className="h-2.5 w-2.5" /> Read-only ({item.info.source_label})
            </span>
          )}
          {isActive && (
            <span className="inline-flex items-center gap-1 rounded bg-sky-50 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:bg-sky-950/60 dark:text-sky-300">
              <CheckCircle2 className="h-3 w-3" /> Active
            </span>
          )}
        </div>
        {item.info.is_managed && !isMaria && (
          <button
            type="button"
            disabled={busy || isActive}
            onClick={() => onSetActive(item.id)}
            className="rounded border border-slate-300 px-2 py-0.5 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            {isActive ? "Selected" : "Set Active"}
          </button>
        )}
      </div>
      <div className="mt-1 font-mono text-[10px] text-slate-500">
        mysqld: {stripVerbatimPath(item.info.mysqld_exe)}
      </div>
      {item.validation.errors.map((err) => (
        <div
          key={err}
          className="mt-1 flex items-center gap-1 text-[11px] text-red-700 dark:text-red-300"
        >
          <XCircle className="h-3 w-3 shrink-0" /> {err}
        </div>
      ))}
      {item.validation.warnings.map((w) => (
        <div
          key={w}
          className="mt-1 flex items-center gap-1 text-[11px] text-amber-700 dark:text-amber-300"
        >
          <AlertTriangle className="h-3 w-3 shrink-0" /> {w}
        </div>
      ))}
    </div>
  );
}

export function MysqlManagerSection({
  overview,
  phpMyAdmin,
  probe,
  databases,
  users,
  backups,
  logs,
  busy,
  onOpenOfficialUrl,
  onSetActiveRuntime,
  onCreateInstance,
  onQuickSetup,
  onInstallPhpMyAdmin,
  onOpenPhpMyAdmin,
  onStopPhpMyAdmin,
  onRequestInitialize,
  onStart,
  onStop,
  onTestConnection,
  onLoadMetadata,
  onCreateDatabase,
  onRequestDropDatabase,
  onCreateUser,
  onGrantDatabase,
  onUpdateUserPassword,
  onRequestDeleteUser,
  onCreateBackup,
  onRequestRestoreBackup,
  onLoadLogs,
}: MysqlManagerSectionProps) {
  const [showNew, setShowNew] = useState(false);
  const [newInstanceId, setNewInstanceId] = useState("default-84");
  const [newPort, setNewPort] = useState(3306);
  const [newDbName, setNewDbName] = useState("");
  const [selectedInstId, setSelectedInstId] = useState<string>("");
  const [newUserName, setNewUserName] = useState("");
  const [newUserHost, setNewUserHost] = useState("127.0.0.1");
  const [newUserPw, setNewUserPw] = useState("");
  const [grantDbByUser, setGrantDbByUser] = useState<Record<string, string>>({});
  const [pwUserKey, setPwUserKey] = useState<string | null>(null);
  const [rotatedPw, setRotatedPw] = useState("");

  const activeRuntime = overview?.active_runtime_id ?? null;
  const instances = overview?.instances ?? [];
  const activeInst =
    instances.find((i) => i.id === selectedInstId) ?? instances[0] ?? null;
  const activeInstRunning = Boolean(
    activeInst &&
      (activeInst.state === "Running" ||
        activeInst.state === "Healthy" ||
        activeInst.state === "Degraded"),
  );

  const [sqlImportMsg, setSqlImportMsg] = useState<string | null>(null);
  const [sqlImportErr, setSqlImportErr] = useState<string | null>(null);
  const [dragDb, setDragDb] = useState<string | null>(null);

  async function handleImportSql(instanceId: string, dbName: string, filePath?: string) {
    setSqlImportMsg(null);
    setSqlImportErr(null);
    try {
      let targetPath = filePath;
      if (!targetPath) {
        if (!hasTauriBridge()) {
          setSqlImportErr("SQL import requires the desktop app.");
          return;
        }
        const picked = await openFileDialog({
          multiple: false,
          filters: [{ name: "SQL dump", extensions: ["sql"] }],
        });
        if (typeof picked !== "string") return;
        targetPath = picked;
      }
      const msg = await importMysqlSqlFile(instanceId, dbName, targetPath);
      setSqlImportMsg(msg);
      onLoadMetadata(instanceId);
    } catch (e) {
      setSqlImportErr(formatError(e));
    }
  }

  return (
    <div className="space-y-4 text-xs">
      {/* Quick Database Server Toggle + phpMyAdmin Bar */}
      <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
        <div className="ld-card flex flex-wrap items-center justify-between gap-3 p-4">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-sky-500/10 text-sky-600 dark:text-sky-400">
              <Database className="h-4.5 w-4.5" />
            </div>
            <div>
              <div className="text-[13px] font-semibold text-slate-900 dark:text-zinc-100">
                MySQL Server
              </div>
              <div className="text-[11px] text-slate-500 dark:text-zinc-400">
                {activeInst
                  ? `${activeInst.id} · ${activeInst.bind_address}:${activeInst.port} · ${activeInstRunning ? "Running" : "Stopped"}`
                  : "No initialized instance yet"}
              </div>
            </div>
          </div>
          <div className="flex items-center gap-2.5">
            <span
              className={`text-[11.5px] font-medium ${
                activeInstRunning
                  ? "text-emerald-600 dark:text-emerald-400"
                  : "text-slate-500 dark:text-zinc-400"
              }`}
            >
              {activeInstRunning ? "On" : "Off"}
            </span>
            <button
              type="button"
              role="switch"
              aria-checked={activeInstRunning}
              aria-label="Toggle MySQL Server"
              disabled={busy || !activeInst?.initialized}
              onClick={() => {
                if (!activeInst) return;
                if (activeInstRunning) onStop(activeInst.id);
                else onStart(activeInst.id);
              }}
              className={`ld-switch ${activeInstRunning ? "ld-switch-on" : "ld-switch-off"}`}
            >
              <span
                className={`ld-switch-thumb ${
                  activeInstRunning ? "translate-x-[16px]" : "translate-x-0"
                }`}
              />
            </button>
          </div>
        </div>

        <div className="ld-card flex flex-wrap items-center justify-between gap-3 p-4">
          <div>
            <div className="flex items-center gap-2 text-[13px] font-semibold text-slate-900 dark:text-zinc-100">
              <span>phpMyAdmin</span>
              {phpMyAdmin?.installed && (
                <span className={phpMyAdmin.running ? "ld-pill-ready" : "ld-pill-muted"}>
                  {phpMyAdmin.running ? `Running :${phpMyAdmin.port}` : `v${phpMyAdmin.version ?? "Ready"}`}
                </span>
              )}
            </div>
            <div className="mt-0.5 text-[11px] text-slate-500 dark:text-zinc-400">
              {phpMyAdmin?.installed
                ? phpMyAdmin.chrome_detected
                  ? "Opens locally in Google Chrome (127.0.0.1 only, cookie login)"
                  : "Opens locally in your default browser (127.0.0.1 only)"
                : "Optional GPLv2 database UI served on 127.0.0.1"}
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            {phpMyAdmin?.installed ? (
              <>
                {onOpenPhpMyAdmin && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={onOpenPhpMyAdmin}
                    className="ld-btn-primary"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    Open phpMyAdmin
                  </button>
                )}
                {phpMyAdmin.running && onStopPhpMyAdmin && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={onStopPhpMyAdmin}
                    className="ld-btn"
                  >
                    Stop
                  </button>
                )}
              </>
            ) : (
              onInstallPhpMyAdmin && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={onInstallPhpMyAdmin}
                  className="ld-btn-primary"
                >
                  Install phpMyAdmin
                </button>
              )
            )}
          </div>
        </div>
      </div>

      <section className="rounded border border-slate-200 bg-white text-xs dark:border-slate-800 dark:bg-slate-900">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-3 py-2 dark:border-slate-800">
        <span className="inline-flex items-center gap-1.5 font-semibold">
          <Database className="h-3.5 w-3.5" /> MySQL Community Server (8.4 LTS)
        </span>
        <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-500">
          <span>Active Runtime: {activeRuntime ?? "None"}</span>
          {activeRuntime && (
            <button
              type="button"
              disabled={busy}
              onClick={() => onSetActiveRuntime(null)}
              className="rounded border border-slate-300 px-2 py-0.5 text-[10px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              Clear
            </button>
          )}
          <button
            type="button"
            disabled={!activeRuntime}
            onClick={() => setShowNew(!showNew)}
            className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[10px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
          >
            <Plus className="h-3 w-3" /> New Instance
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50 px-3 py-1.5 text-[10px] text-slate-600 dark:border-slate-800 dark:bg-slate-950 dark:text-slate-400">
        <span>
          GPLv2 · Guided ZIP import only (no MSI, no Windows service, no force-kill on stop).
          MariaDB is read-only/unsupported in v1.0. Credentials stored in Windows Credential Manager.
        </span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() =>
              onOpenOfficialUrl("MySQL 8.4 Downloads", "https://dev.mysql.com/downloads/mysql/")
            }
            className="inline-flex items-center gap-1 text-sky-700 hover:underline dark:text-sky-400"
          >
            <ExternalLink className="h-2.5 w-2.5" /> Official Download
          </button>
          <button
            type="button"
            onClick={() =>
              onOpenOfficialUrl(
                "MySQL 8.4 Windows Docs",
                "https://dev.mysql.com/doc/refman/8.4/en/windows-installation.html",
              )
            }
            className="inline-flex items-center gap-1 text-sky-700 hover:underline dark:text-sky-400"
          >
            <ExternalLink className="h-2.5 w-2.5" /> Docs
          </button>
        </div>
      </div>

      {showNew && activeRuntime && (
        <div className="flex flex-wrap items-end gap-2 border-b border-slate-200 bg-slate-50 p-3 dark:border-slate-800 dark:bg-slate-950">
          <label className="space-y-1">
            <span className="block text-[10px] text-slate-500">Instance ID</span>
            <input
              type="text"
              value={newInstanceId}
              onChange={(e) => setNewInstanceId(e.target.value)}
              className="w-40 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
          </label>
          <label className="space-y-1">
            <span className="block text-[10px] text-slate-500">Port (127.0.0.1)</span>
            <input
              type="number"
              min={1}
              max={65535}
              value={newPort}
              onChange={(e) => setNewPort(Number(e.target.value))}
              className="w-24 rounded border border-slate-300 bg-white px-2 py-1 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
          </label>
          <button
            type="button"
            disabled={busy || !newInstanceId.trim()}
            onClick={() => {
              onCreateInstance(activeRuntime, newInstanceId.trim(), newPort);
              setShowNew(false);
            }}
            className="rounded bg-slate-900 px-3 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600"
          >
            Create Uninitialized Instance
          </button>
        </div>
      )}

      {/* 1-Click Auto-Initialize Banner when managed runtime exists but no instance yet */}
      {instances.length === 0 && (overview?.managed.length ?? 0) > 0 && onQuickSetup && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-emerald-200 bg-emerald-50/70 px-3 py-2.5 text-[11px] text-emerald-950 dark:border-emerald-900 dark:bg-emerald-950/30 dark:text-emerald-100">
          <span>
            MySQL runtime is imported! Create and initialize your default local instance in one
            click (automatically avoids port 3306 if occupied).
          </span>
          <button
            type="button"
            disabled={busy}
            onClick={() => onQuickSetup(activeRuntime ?? overview!.managed[0].id)}
            className="shrink-0 rounded bg-emerald-700 px-3 py-1 text-[11px] font-medium text-white hover:bg-emerald-800 disabled:opacity-50"
          >
            1-Click Initialize MySQL
          </button>
        </div>
      )}

      {/* Managed MySQL Instances */}
      {instances.length > 0 && (
        <div className="divide-y divide-slate-200 border-b border-slate-200 dark:divide-slate-800 dark:border-slate-800">
          {instances.map((inst) => {
            const isRunning =
              inst.state === "Running" || inst.state === "Healthy" || inst.state === "Degraded";
            return (
              <div key={inst.id} className="space-y-2 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => setSelectedInstId(inst.id)}
                      className="font-semibold hover:underline"
                    >
                      {inst.id}
                    </button>
                    <StateBadge state={inst.state} />
                    <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] dark:bg-slate-800">
                      {inst.bind_address}:{inst.port}
                    </code>
                    {inst.pid && <code className="text-[10px] text-slate-500">PID {inst.pid}</code>}
                    {inst.initialization_interrupted && (
                      <span className="inline-flex items-center gap-1 rounded bg-red-50 px-1.5 py-0.5 text-[10px] text-red-700 dark:bg-red-950/60 dark:text-red-300">
                        <AlertTriangle className="h-3 w-3" /> Init Interrupted
                      </span>
                    )}
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {!inst.initialized && !inst.initialization_interrupted && (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => onRequestInitialize(inst)}
                        className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-800 hover:bg-amber-100 disabled:opacity-50 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
                      >
                        Initialize…
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={busy || !inst.initialized || isRunning}
                      onClick={() => onStart(inst.id)}
                      className="inline-flex items-center gap-1 rounded border border-emerald-300 bg-emerald-50 px-2 py-0.5 text-[11px] text-emerald-800 disabled:opacity-50 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300"
                    >
                      <Play className="h-2.5 w-2.5" /> Start
                    </button>
                    <button
                      type="button"
                      disabled={busy || !isRunning}
                      onClick={() => onStop(inst.id)}
                      className="inline-flex items-center gap-1 rounded border border-red-300 bg-red-50 px-2 py-0.5 text-[11px] text-red-800 disabled:opacity-50 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
                    >
                      <Square className="h-2.5 w-2.5" /> Graceful Stop
                    </button>
                    <button
                      type="button"
                      disabled={busy || !isRunning}
                      onClick={() => onTestConnection(inst.id)}
                      className="rounded border border-slate-300 px-2 py-0.5 text-[11px] disabled:opacity-50 dark:border-slate-600"
                    >
                      Test Connection
                    </button>
                    <button
                      type="button"
                      disabled={busy || !isRunning}
                      onClick={() => onLoadMetadata(inst.id)}
                      className="rounded border border-slate-300 px-2 py-0.5 text-[11px] disabled:opacity-50 dark:border-slate-600"
                    >
                      Load DBs/Users
                    </button>
                    <button
                      type="button"
                      disabled={busy || !isRunning}
                      onClick={() => onCreateBackup(inst.id, null)}
                      className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] disabled:opacity-50 dark:border-slate-600"
                    >
                      <Archive className="h-2.5 w-2.5" /> Full Backup
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => onLoadLogs(inst.id)}
                      className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] disabled:opacity-50 dark:border-slate-600"
                    >
                      <FileText className="h-2.5 w-2.5" /> Error Log
                    </button>
                  </div>
                </div>
                <div className="font-mono text-[10px] text-slate-500">
                  <div>datadir: {stripVerbatimPath(inst.data_dir)}</div>
                  <div>config: {stripVerbatimPath(inst.config_path)}</div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {probe && (
        <div className="border-b border-slate-200 bg-emerald-50/50 px-3 py-2 text-[11px] dark:border-slate-800 dark:bg-emerald-950/20">
          Connected: MySQL <code>{probe.server_version}</code> · {probe.database_count} database(s)
          · datadir match:{" "}
          <strong>{probe.datadir_matches_expected ? "Verified" : "MISMATCH"}</strong>
        </div>
      )}

      {/* Databases / Users / Backups */}
      {activeInst && (databases.length > 0 || users.length > 0 || backups.length > 0) && (
        <div className="space-y-3 border-b border-slate-200 p-3 dark:border-slate-800">
          <div className="flex flex-wrap items-center gap-2">
            <input
              type="text"
              placeholder="new_database_name"
              value={newDbName}
              onChange={(e) => setNewDbName(e.target.value)}
              className="w-48 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
            />
            <button
              type="button"
              disabled={busy || !newDbName.trim()}
              onClick={() => {
                onCreateDatabase(activeInst.id, newDbName.trim());
                setNewDbName("");
              }}
              className="rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              Create DB
            </button>
          </div>
          {sqlImportMsg && (
            <div className="rounded border border-emerald-400/30 bg-emerald-500/10 px-2.5 py-1.5 text-[11px] text-emerald-700 dark:text-emerald-300">
              {sqlImportMsg}
            </div>
          )}
          {sqlImportErr && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded border border-rose-400/30 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-700 dark:text-rose-200">
              <span>{sqlImportErr}</span>
              <ErrorExplainerButton errorText={sqlImportErr} />
            </div>
          )}
          {databases.length > 0 && (
            <div className="space-y-1">
              <div className="text-[10px] font-semibold uppercase tracking-wide text-slate-500">
                Databases ({databases.length}) — drop a .sql file onto any database card to import
              </div>
              <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                {databases.map((d) => (
                  <div
                    key={d.name}
                    onDragOver={(e) => {
                      if (d.is_system) return;
                      e.preventDefault();
                      setDragDb(d.name);
                    }}
                    onDragLeave={() => setDragDb(null)}
                    onDrop={(e) => {
                      if (d.is_system) return;
                      e.preventDefault();
                      setDragDb(null);
                      const file = e.dataTransfer?.files?.[0] as (File & { path?: string }) | undefined;
                      if (file?.path) {
                        void handleImportSql(activeInst.id, d.name, file.path);
                      } else if (file) {
                        setSqlImportErr("Drag-and-drop path unavailable in web preview; click Import .sql instead.");
                      }
                    }}
                    className={`flex items-center justify-between rounded border px-2 py-1 text-[11px] transition ${
                      dragDb === d.name
                        ? "border-sky-500 bg-sky-50 dark:bg-sky-950/40"
                        : "border-slate-200 dark:border-slate-800"
                    }`}
                  >
                    <span className="font-mono">
                      {d.name}{" "}
                      <span className="text-[10px] text-slate-400">
                        ({d.table_count} tables)
                      </span>
                    </span>
                    {d.is_system ? (
                      <span className="text-[10px] text-slate-400">system</span>
                    ) : (
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleImportSql(activeInst.id, d.name)}
                          className="rounded border border-sky-300 px-1.5 py-0.5 text-[10px] text-sky-700 dark:border-sky-800 dark:text-sky-300 cursor-pointer"
                        >
                          Import .sql
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => onCreateBackup(activeInst.id, d.name)}
                          className="rounded border border-slate-300 px-1.5 py-0.5 text-[10px] dark:border-slate-700 cursor-pointer"
                        >
                          Export
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => onRequestDropDatabase(activeInst.id, d.name)}
                          className="inline-flex items-center gap-0.5 rounded border border-red-300 px-1.5 py-0.5 text-[10px] text-red-700 dark:border-red-800 dark:text-red-300 cursor-pointer"
                        >
                          <Trash2 className="h-2.5 w-2.5" /> Drop…
                        </button>
                      </div>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}
          {users.length > 0 && (
            <div className="space-y-2">
              <div className="text-[10px] font-semibold uppercase tracking-wide text-slate-500">
                Database Users (Loopback-only, DB-scoped privileges)
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                <input
                  type="text"
                  placeholder="app_user (max 32)"
                  maxLength={MAX_MYSQL_USERNAME_LEN}
                  value={newUserName}
                  onChange={(e) => setNewUserName(e.target.value)}
                  className="w-36 rounded border border-slate-300 bg-white px-2 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
                />
                <select
                  value={newUserHost}
                  onChange={(e) => setNewUserHost(e.target.value)}
                  className="rounded border border-slate-300 bg-white px-1.5 py-0.5 font-mono text-[11px] dark:border-slate-700 dark:bg-slate-900"
                >
                  <option value="127.0.0.1">127.0.0.1</option>
                  <option value="localhost">localhost</option>
                </select>
                <input
                  type="password"
                  placeholder="Password (min 8)"
                  value={newUserPw}
                  onChange={(e) => setNewUserPw(e.target.value)}
                  autoComplete="new-password"
                  className="w-36 rounded border border-slate-300 bg-white px-2 py-0.5 text-[11px] dark:border-slate-700 dark:bg-slate-900"
                />
                <button
                  type="button"
                  disabled={
                    busy ||
                    !newUserName.trim() ||
                    newUserName.trim().length > MAX_MYSQL_USERNAME_LEN ||
                    !MYSQL_IDENTIFIER_RE.test(newUserName.trim()) ||
                    newUserPw.length < 8
                  }
                  onClick={() => {
                    onCreateUser(activeInst.id, newUserName.trim(), newUserHost, newUserPw);
                    setNewUserName("");
                    setNewUserPw("");
                  }}
                  className="rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
                >
                  Create User
                </button>
              </div>
              <div className="space-y-1">
                {users.map((u) => {
                  const key = `${u.user}@${u.host}`;
                  const isProtected =
                    u.user.toLowerCase() === "root" || u.user.toLowerCase().startsWith("mysql.");
                  const isLoopback =
                    u.host === "127.0.0.1" || u.host === "localhost" || u.host === "::1";
                  const nonSysDbs = databases.filter((d) => !d.is_system);
                  const selectedDb = grantDbByUser[key] ?? nonSysDbs[0]?.name ?? "";
                  return (
                    <div
                      key={key}
                      className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 px-2 py-1 text-[10px] dark:border-slate-800"
                    >
                      <span className="font-mono">
                        {key}
                        {u.account_locked && (
                          <span className="ml-1 text-slate-400">(locked)</span>
                        )}
                      </span>
                      {isProtected || !isLoopback ? (
                        <span className="text-slate-400">
                          {isProtected ? "protected" : "non-loopback"}
                        </span>
                      ) : (
                        <div className="flex flex-wrap items-center gap-1">
                          {nonSysDbs.length > 0 && (
                            <>
                              <select
                                value={selectedDb}
                                onChange={(e) =>
                                  setGrantDbByUser((prev) => ({
                                    ...prev,
                                    [key]: e.target.value,
                                  }))
                                }
                                className="rounded border border-slate-300 bg-white px-1 py-0.5 font-mono text-[10px] dark:border-slate-700 dark:bg-slate-900"
                              >
                                {nonSysDbs.map((d) => (
                                  <option key={d.name} value={d.name}>
                                    {d.name}
                                  </option>
                                ))}
                              </select>
                              <button
                                type="button"
                                disabled={busy || !selectedDb}
                                onClick={() =>
                                  onGrantDatabase(activeInst.id, u.user, u.host, selectedDb)
                                }
                                className="rounded border border-slate-300 px-1.5 py-0.5 dark:border-slate-700"
                              >
                                Grant DB
                              </button>
                            </>
                          )}
                          {pwUserKey === key ? (
                            <>
                              <input
                                type="password"
                                placeholder="New password"
                                value={rotatedPw}
                                onChange={(e) => setRotatedPw(e.target.value)}
                                autoComplete="new-password"
                                className="w-28 rounded border border-slate-300 bg-white px-1.5 py-0.5 text-[10px] dark:border-slate-700 dark:bg-slate-900"
                              />
                              <button
                                type="button"
                                disabled={busy || rotatedPw.length < 8}
                                onClick={() => {
                                  onUpdateUserPassword(activeInst.id, u.user, u.host, rotatedPw);
                                  setRotatedPw("");
                                  setPwUserKey(null);
                                }}
                                className="rounded border border-emerald-300 px-1.5 py-0.5 text-emerald-700 dark:border-emerald-800 dark:text-emerald-300"
                              >
                                Save
                              </button>
                              <button
                                type="button"
                                onClick={() => {
                                  setRotatedPw("");
                                  setPwUserKey(null);
                                }}
                                className="rounded border border-slate-300 px-1.5 py-0.5 dark:border-slate-700"
                              >
                                Cancel
                              </button>
                            </>
                          ) : (
                            <button
                              type="button"
                              disabled={busy}
                              onClick={() => {
                                setRotatedPw("");
                                setPwUserKey(key);
                              }}
                              className="rounded border border-slate-300 px-1.5 py-0.5 dark:border-slate-700"
                            >
                              Password
                            </button>
                          )}
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => onRequestDeleteUser(activeInst.id, u.user, u.host)}
                            className="inline-flex items-center gap-0.5 rounded border border-red-300 px-1.5 py-0.5 text-red-700 dark:border-red-800 dark:text-red-300"
                          >
                            <Trash2 className="h-2.5 w-2.5" /> Delete…
                          </button>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          )}
          {backups.length > 0 && (
            <div className="space-y-1">
              <div className="text-[10px] font-semibold uppercase tracking-wide text-slate-500">
                Verified Backups ({backups.length})
              </div>
              {backups.map((b) => (
                <div
                  key={b.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 px-2 py-1 text-[10px] dark:border-slate-800"
                >
                  <span className="font-mono">
                    {b.file_path} ({Math.round(b.size_bytes / 1024)} KB)
                  </span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => onRequestRestoreBackup(activeInst.id, b)}
                    className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-amber-800 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
                  >
                    Restore…
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {logs && (
        <div className="border-b border-slate-200 p-3 dark:border-slate-800">
          <div className="mb-1 flex items-center justify-between text-[11px]">
            <span className="font-semibold">MySQL error.log</span>
            <code className="text-[10px] text-slate-500">{logs.file_path}</code>
          </div>
          <pre className="max-h-40 overflow-auto rounded bg-slate-950 p-2 font-mono text-[10px] text-slate-200">
            {logs.lines.length > 0 ? logs.lines.join("\n") : "(log is empty)"}
          </pre>
        </div>
      )}

      {overview && overview.managed.length > 0 && (
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {overview.managed.map((item) => (
            <InstallCard
              key={item.id}
              item={item}
              isActive={item.id === activeRuntime}
              busy={busy}
              onSetActive={onSetActiveRuntime}
            />
          ))}
        </div>
      )}

      {overview && overview.external.length > 0 && (
        <div className="border-t border-slate-200 dark:border-slate-800">
          <div className="bg-slate-50 px-3 py-1 text-[10px] font-semibold uppercase tracking-wide text-slate-500 dark:bg-slate-950">
            Detected External MySQL / MariaDB (Read-Only)
          </div>
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {overview.external.map((item) => (
              <InstallCard
                key={item.info.mysqld_exe}
                item={item}
                isActive={false}
                busy={busy}
                onSetActive={onSetActiveRuntime}
              />
            ))}
          </div>
        </div>
      )}

      {(!overview || (overview.managed.length === 0 && overview.external.length === 0)) && (
        <p className="px-3 py-3 text-[11px] text-slate-500 dark:text-slate-400">
          No MySQL installations detected yet. Import a MySQL 8.4 LTS Windows x64 ZIP archive below.
        </p>
      )}
    </section>
    </div>
  );
}
