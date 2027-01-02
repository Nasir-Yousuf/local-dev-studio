import { useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { hasTauriBridge } from "../../api/client";
import { importMysqlSqlFile } from "../../api/tools";
import { ErrorExplainerButton } from "../../components/ErrorExplainerButton";
import { formatError, stripVerbatimPath } from "../../utils/format";
import {
  Archive,
  ChevronDown,
  ChevronRight,
  Database,
  ExternalLink,
  FileText,
  Lock,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import type {
  BackupRecord,
  DatabaseInfo,
  MysqlIdentityProbe,
  MysqlInstanceSummary,
  MysqlLogResult,
  MysqlOverview,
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

export function MysqlManagerSection({
  overview,
  phpMyAdmin,
  probe,
  databases,
  users,
  backups,
  logs,
  busy,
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
  const [selectedInstId, setSelectedInstId] = useState<string>("");
  const [showNewDb, setShowNewDb] = useState(false);
  const [newDbName, setNewDbName] = useState("");
  const [showNewInstance, setShowNewInstance] = useState(false);
  const [newInstanceId, setNewInstanceId] = useState("default-84");
  const [newPort, setNewPort] = useState(3306);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [showExternal, setShowExternal] = useState(false);
  const [showLogs, setShowLogs] = useState(false);

  const [newUserName, setNewUserName] = useState("");
  const [newUserHost, setNewUserHost] = useState("127.0.0.1");
  const [newUserPw, setNewUserPw] = useState("");
  const [grantDbByUser, setGrantDbByUser] = useState<Record<string, string>>({});
  const [pwUserKey, setPwUserKey] = useState<string | null>(null);
  const [rotatedPw, setRotatedPw] = useState("");

  const [sqlImportMsg, setSqlImportMsg] = useState<string | null>(null);
  const [sqlImportErr, setSqlImportErr] = useState<string | null>(null);
  const [dragDb, setDragDb] = useState<string | null>(null);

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
  const mysqlVersionLabel =
    overview?.managed.find((m) => m.id === activeRuntime)?.info.version.raw ??
    overview?.managed[0]?.info.version.raw ??
    "8.4 LTS";
  const externalInstalls = overview?.external ?? [];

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
    <div className="space-y-5 text-[12.5px]">
      {/* Primary Top Bar: MySQL 8.4 LTS status + On/Off toggle + port + Open phpMyAdmin */}
      <div className="ld-card flex flex-wrap items-center justify-between gap-4 px-5 py-4">
        <div className="flex min-w-0 items-center gap-3.5">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-blue-50 text-blue-600 dark:bg-blue-500/15 dark:text-blue-400">
            <Database className="h-5 w-5" />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[14.5px] font-semibold tracking-tight text-[var(--ld-text)]">
                MySQL {mysqlVersionLabel}
              </span>
              {activeInst ? (
                <span className={activeInstRunning ? "ld-pill-ready" : "ld-pill-muted"}>
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${
                      activeInstRunning ? "bg-emerald-500" : "bg-slate-400"
                    }`}
                  />
                  {activeInstRunning ? "Running" : activeInst.initialized ? "Stopped" : "Setup needed"}
                </span>
              ) : (
                <span className="ld-pill-muted">Not initialized</span>
              )}
              {activeInst && (
                <code className="rounded-md bg-[var(--ld-bg-subtle)] px-2 py-0.5 font-mono text-[11.5px] text-[var(--ld-text-secondary)]">
                  :{activeInst.port}
                </code>
              )}
            </div>
            {instances.length > 1 && (
              <div className="mt-1 flex items-center gap-1.5">
                {instances.map((inst) => (
                  <button
                    key={inst.id}
                    type="button"
                    onClick={() => setSelectedInstId(inst.id)}
                    className={`rounded-full px-2 py-0.5 text-[10.5px] font-medium cursor-pointer ${
                      activeInst?.id === inst.id
                        ? "bg-blue-50 text-blue-700 dark:bg-blue-500/15 dark:text-blue-300"
                        : "text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)]"
                    }`}
                  >
                    {inst.id}
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          {activeInst?.initialized ? (
            <div className="flex items-center gap-2">
              <span className="text-[12px] font-medium text-[var(--ld-text-secondary)]">
                {activeInstRunning ? "On" : "Off"}
              </span>
              <button
                type="button"
                role="switch"
                aria-checked={activeInstRunning}
                aria-label="Toggle MySQL Server"
                disabled={busy}
                onClick={() => {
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
          ) : activeInst && !activeInst.initialization_interrupted ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => onRequestInitialize(activeInst)}
              className="ld-btn"
            >
              Initialize
            </button>
          ) : (overview?.managed.length ?? 0) > 0 && onQuickSetup ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => onQuickSetup(activeRuntime ?? overview!.managed[0].id)}
              className="ld-btn"
            >
              Initialize MySQL
            </button>
          ) : null}

          <div className="h-5 w-px bg-[var(--ld-border)]" aria-hidden="true" />

          {phpMyAdmin?.installed ? (
            <div className="flex items-center gap-1.5">
              {onOpenPhpMyAdmin && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={onOpenPhpMyAdmin}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-[#1e3a8a] px-3.5 py-2 text-[12px] font-medium text-white shadow-sm transition hover:bg-[#1e3373] disabled:opacity-50 cursor-pointer"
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
                  className="ld-btn px-2.5 py-2 text-[12px]"
                >
                  Stop
                </button>
              )}
            </div>
          ) : (
            onInstallPhpMyAdmin && (
              <button
                type="button"
                disabled={busy}
                onClick={onInstallPhpMyAdmin}
                className="ld-btn px-3 py-2 text-[12px]"
              >
                Install phpMyAdmin
              </button>
            )
          )}
        </div>
      </div>

      {/* Inline connection probe feedback */}
      {probe && (
        <div className="rounded-xl border border-emerald-200 bg-emerald-50/70 px-4 py-2.5 text-[12px] text-emerald-900 dark:border-emerald-900/60 dark:bg-emerald-950/35 dark:text-emerald-200">
          Connected to MySQL <code className="font-mono">{probe.server_version}</code> ·{" "}
          {probe.database_count} database(s)
        </div>
      )}

      {/* Databases Card */}
      <section className="ld-card overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <h3 className="text-[13.5px] font-semibold text-[var(--ld-text)]">Databases</h3>
            <span className="ld-pill-muted">{databases.length}</span>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={busy || !activeInstRunning}
              onClick={() => setShowNewDb((v) => !v)}
              className="inline-flex items-center gap-1 rounded-lg bg-[#1e3a8a] px-3 py-1.5 text-[12px] font-medium text-white shadow-sm hover:bg-[#1e3373] disabled:opacity-45 cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5" /> New Database
            </button>
            <button
              type="button"
              disabled={busy || !activeInstRunning}
              onClick={() => activeInst && onCreateBackup(activeInst.id, null)}
              className="ld-btn px-2.5 py-1.5 text-[12px]"
            >
              <Archive className="h-3.5 w-3.5" /> Backup
            </button>
            <button
              type="button"
              disabled={busy || !activeInstRunning}
              onClick={() => activeInst && onTestConnection(activeInst.id)}
              className="ld-btn px-2.5 py-1.5 text-[12px]"
            >
              Test Connection
            </button>
            {activeInstRunning && (
              <button
                type="button"
                disabled={busy}
                onClick={() => activeInst && onLoadMetadata(activeInst.id)}
                className="ld-btn px-2.5 py-1.5 text-[12px]"
                title="Refresh databases, users, and backups"
              >
                <RefreshCw className="h-3.5 w-3.5" />
              </button>
            )}
            <button
              type="button"
              disabled={busy || !activeInst}
              onClick={() => {
                if (!activeInst) return;
                setShowLogs((v) => !v);
                onLoadLogs(activeInst.id);
              }}
              className="ld-btn px-2.5 py-1.5 text-[12px]"
            >
              <FileText className="h-3.5 w-3.5" /> Error Log
            </button>
          </div>
        </div>

        {/* Inline + New Database form */}
        {showNewDb && activeInst && (
          <div className="flex flex-wrap items-center gap-2 border-b border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] px-5 py-3">
            <input
              type="text"
              autoFocus
              placeholder="new_database_name"
              value={newDbName}
              onChange={(e) => setNewDbName(e.target.value)}
              className="w-60 rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-3 py-1.5 font-mono text-[12px] outline-none focus:border-blue-500"
            />
            <button
              type="button"
              disabled={busy || !newDbName.trim()}
              onClick={() => {
                onCreateDatabase(activeInst.id, newDbName.trim());
                setNewDbName("");
                setShowNewDb(false);
              }}
              className="rounded-lg bg-[#1e3a8a] px-3 py-1.5 text-[12px] font-medium text-white hover:bg-[#1e3373] disabled:opacity-50 cursor-pointer"
            >
              Create
            </button>
            <button
              type="button"
              onClick={() => setShowNewDb(false)}
              className="ld-btn px-2.5 py-1.5 text-[12px]"
            >
              Cancel
            </button>
          </div>
        )}

        {sqlImportMsg && (
          <div className="border-b border-[var(--ld-border)] bg-emerald-50/70 px-5 py-2 text-[12px] text-emerald-800 dark:bg-emerald-950/30 dark:text-emerald-200">
            {sqlImportMsg}
          </div>
        )}
        {sqlImportErr && (
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ld-border)] bg-rose-50/70 px-5 py-2 text-[12px] text-rose-800 dark:bg-rose-950/30 dark:text-rose-200">
            <span>{sqlImportErr}</span>
            <ErrorExplainerButton errorText={sqlImportErr} />
          </div>
        )}

        {databases.length === 0 ? (
          <div className="px-5 py-10 text-center text-[12.5px] text-[var(--ld-text-secondary)]">
            {!activeInst
              ? "MySQL 8.4 is ready to initialize."
              : !activeInstRunning
                ? "Turn MySQL On to view and manage your databases."
                : "No databases loaded yet — click Refresh or create a new database."}
          </div>
        ) : (
          <div className="divide-y divide-[var(--ld-border)]">
            {databases.map((d) => (
              <div
                key={d.name}
                onDragOver={(e) => {
                  if (d.is_system || !activeInst) return;
                  e.preventDefault();
                  setDragDb(d.name);
                }}
                onDragLeave={() => setDragDb(null)}
                onDrop={(e) => {
                  if (d.is_system || !activeInst) return;
                  e.preventDefault();
                  setDragDb(null);
                  const file = e.dataTransfer?.files?.[0] as (File & { path?: string }) | undefined;
                  if (file?.path) {
                    void handleImportSql(activeInst.id, d.name, file.path);
                  } else if (file) {
                    setSqlImportErr(
                      "Drag-and-drop path unavailable in web preview; click Import .sql instead.",
                    );
                  }
                }}
                className={`flex flex-wrap items-center justify-between gap-3 px-5 py-3 transition ${
                  dragDb === d.name
                    ? "bg-blue-50 dark:bg-blue-950/30"
                    : "hover:bg-[var(--ld-bg-hover)]/60"
                }`}
              >
                <div className="flex min-w-0 items-center gap-2.5">
                  <span className="font-mono text-[13px] font-medium text-[var(--ld-text)]">
                    {d.name}
                  </span>
                  <span className="text-[11.5px] text-[var(--ld-text-secondary)]">
                    {d.table_count} table{d.table_count === 1 ? "" : "s"}
                  </span>
                  {d.is_system && <span className="ld-pill-muted text-[10.5px]">system</span>}
                </div>

                {!d.is_system && activeInst && (
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleImportSql(activeInst.id, d.name)}
                      className="ld-btn px-2.5 py-1 text-[11.5px]"
                    >
                      Import .sql
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => onCreateBackup(activeInst.id, d.name)}
                      className="ld-btn px-2.5 py-1 text-[11.5px]"
                    >
                      Export
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => onRequestDropDatabase(activeInst.id, d.name)}
                      className="ld-btn border-rose-200 px-2.5 py-1 text-[11.5px] text-rose-600 hover:bg-rose-50 dark:border-rose-900/60 dark:text-rose-400 dark:hover:bg-rose-950/40"
                    >
                      <Trash2 className="h-3 w-3" /> Drop
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Error log panel (collapsed unless toggled) */}
      {showLogs && logs && (
        <section className="ld-card overflow-hidden">
          <div className="flex items-center justify-between border-b border-[var(--ld-border)] px-5 py-2.5 text-[12px]">
            <span className="font-semibold text-[var(--ld-text)]">MySQL error.log</span>
            <code className="font-mono text-[10.5px] text-[var(--ld-text-secondary)]">
              {stripVerbatimPath(logs.file_path)}
            </code>
          </div>
          <pre className="max-h-48 overflow-auto bg-slate-950 p-4 font-mono text-[11px] text-slate-200">
            {logs.lines.length > 0 ? logs.lines.join("\n") : "(log is empty)"}
          </pre>
        </section>
      )}

      {/* Collapsible Users, Backups & Instances */}
      {activeInst && (
        <section className="ld-card overflow-hidden">
          <button
            type="button"
            aria-expanded={showAdvanced}
            onClick={() => setShowAdvanced((v) => !v)}
            className="flex w-full items-center justify-between px-5 py-3 text-left text-[12.5px] text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)]/50 cursor-pointer"
          >
            <span className="inline-flex items-center gap-2 font-medium text-[var(--ld-text)]">
              {showAdvanced ? (
                <ChevronDown className="h-4 w-4 text-[var(--ld-text-secondary)]" />
              ) : (
                <ChevronRight className="h-4 w-4 text-[var(--ld-text-secondary)]" />
              )}
              Users, Backups &amp; Instances
              <span className="text-[11.5px] font-normal text-[var(--ld-text-secondary)]">
                ({users.length} users · {backups.length} backups)
              </span>
            </span>
          </button>

          {showAdvanced && (
            <div className="space-y-5 border-t border-[var(--ld-border)] px-5 py-4 text-[12px]">
              {/* Users */}
              <div className="space-y-2.5">
                <div className="font-semibold text-[var(--ld-text)]">Users</div>
                <div className="flex flex-wrap items-center gap-2">
                  <input
                    type="text"
                    placeholder="app_user"
                    maxLength={MAX_MYSQL_USERNAME_LEN}
                    value={newUserName}
                    onChange={(e) => setNewUserName(e.target.value)}
                    className="w-36 rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-2.5 py-1 font-mono text-[11.5px]"
                  />
                  <select
                    value={newUserHost}
                    onChange={(e) => setNewUserHost(e.target.value)}
                    className="rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-2 py-1 font-mono text-[11.5px]"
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
                    className="w-36 rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-2.5 py-1 text-[11.5px]"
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
                    className="ld-btn px-2.5 py-1 text-[11.5px]"
                  >
                    Create User
                  </button>
                </div>

                {users.length > 0 && (
                  <div className="divide-y divide-[var(--ld-border)] rounded-lg border border-[var(--ld-border)]">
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
                          className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-[11.5px]"
                        >
                          <span className="font-mono">{key}</span>
                          {isProtected || !isLoopback ? (
                            <span className="text-[11px] text-[var(--ld-text-secondary)]">
                              {isProtected ? "protected" : "non-loopback"}
                            </span>
                          ) : (
                            <div className="flex flex-wrap items-center gap-1.5">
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
                                    className="rounded border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-1.5 py-0.5 font-mono text-[11px]"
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
                                    className="ld-btn px-2 py-0.5 text-[11px]"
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
                                    className="w-28 rounded border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-1.5 py-0.5 text-[11px]"
                                  />
                                  <button
                                    type="button"
                                    disabled={busy || rotatedPw.length < 8}
                                    onClick={() => {
                                      onUpdateUserPassword(
                                        activeInst.id,
                                        u.user,
                                        u.host,
                                        rotatedPw,
                                      );
                                      setRotatedPw("");
                                      setPwUserKey(null);
                                    }}
                                    className="ld-btn px-2 py-0.5 text-[11px]"
                                  >
                                    Save
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setRotatedPw("");
                                      setPwUserKey(null);
                                    }}
                                    className="ld-btn px-2 py-0.5 text-[11px]"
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
                                  className="ld-btn px-2 py-0.5 text-[11px]"
                                >
                                  Password
                                </button>
                              )}
                              <button
                                type="button"
                                disabled={busy}
                                onClick={() => onRequestDeleteUser(activeInst.id, u.user, u.host)}
                                className="ld-btn border-rose-200 px-2 py-0.5 text-[11px] text-rose-600"
                              >
                                Delete
                              </button>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* Backups */}
              {backups.length > 0 && (
                <div className="space-y-2">
                  <div className="font-semibold text-[var(--ld-text)]">Backups</div>
                  <div className="divide-y divide-[var(--ld-border)] rounded-lg border border-[var(--ld-border)]">
                    {backups.map((b) => (
                      <div
                        key={b.id}
                        className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-[11.5px]"
                      >
                        <span className="truncate font-mono text-[var(--ld-text-secondary)]">
                          {stripVerbatimPath(b.file_path)} ({Math.round(b.size_bytes / 1024)} KB)
                        </span>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => onRequestRestoreBackup(activeInst.id, b)}
                          className="ld-btn px-2 py-0.5 text-[11px]"
                        >
                          Restore
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Managed runtimes & new instance */}
              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--ld-border)] pt-3">
                <span className="text-[11.5px] text-[var(--ld-text-secondary)]">
                  Active runtime: <code className="font-mono">{activeRuntime ?? "None"}</code>
                </span>
                <div className="flex items-center gap-2">
                  {activeRuntime && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => setShowNewInstance((v) => !v)}
                      className="ld-btn px-2.5 py-1 text-[11px]"
                    >
                      <Plus className="h-3 w-3" /> New Instance
                    </button>
                  )}
                  {overview &&
                    overview.managed.map((m) =>
                      m.id !== activeRuntime ? (
                        <button
                          key={m.id}
                          type="button"
                          disabled={busy}
                          onClick={() => onSetActiveRuntime(m.id)}
                          className="ld-btn px-2.5 py-1 text-[11px]"
                        >
                          Use MySQL {m.info.version.raw}
                        </button>
                      ) : null,
                    )}
                </div>
              </div>

              {showNewInstance && activeRuntime && (
                <div className="flex flex-wrap items-end gap-2 rounded-lg bg-[var(--ld-bg-subtle)] p-3">
                  <label className="space-y-1">
                    <span className="block text-[11px] text-[var(--ld-text-secondary)]">
                      Instance ID
                    </span>
                    <input
                      type="text"
                      value={newInstanceId}
                      onChange={(e) => setNewInstanceId(e.target.value)}
                      className="w-40 rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-2.5 py-1 font-mono text-[11.5px]"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="block text-[11px] text-[var(--ld-text-secondary)]">Port</span>
                    <input
                      type="number"
                      min={1}
                      max={65535}
                      value={newPort}
                      onChange={(e) => setNewPort(Number(e.target.value))}
                      className="w-24 rounded-lg border border-[var(--ld-border-strong)] bg-[var(--ld-bg-card)] px-2.5 py-1 font-mono text-[11.5px]"
                    />
                  </label>
                  <button
                    type="button"
                    disabled={busy || !newInstanceId.trim()}
                    onClick={() => {
                      onCreateInstance(activeRuntime, newInstanceId.trim(), newPort);
                      setShowNewInstance(false);
                    }}
                    className="ld-btn-primary px-3 py-1.5 text-[11.5px]"
                  >
                    Create Instance
                  </button>
                </div>
              )}
            </div>
          )}
        </section>
      )}

      {/* Subtle collapsed External Installs (never shows scary red MariaDB text by default!) */}
      {externalInstalls.length > 0 && (
        <section className="ld-card overflow-hidden">
          <button
            type="button"
            aria-expanded={showExternal}
            onClick={() => setShowExternal((v) => !v)}
            className="flex w-full items-center justify-between px-5 py-2.5 text-left text-[12px] text-[var(--ld-text-secondary)] hover:bg-[var(--ld-bg-hover)]/50 cursor-pointer"
          >
            <span className="inline-flex items-center gap-1.5">
              {showExternal ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              External installs detected (read-only) · {externalInstalls.length}
            </span>
          </button>
          {showExternal && (
            <div className="divide-y divide-[var(--ld-border)] border-t border-[var(--ld-border)]">
              {externalInstalls.map((item) => {
                const isMaria = item.info.engine === "maria_db_unsupported";
                return (
                  <div
                    key={item.info.mysqld_exe}
                    className="flex flex-wrap items-center justify-between gap-2 px-5 py-2.5 text-[11.5px]"
                  >
                    <div className="flex items-center gap-2">
                      <Lock className="h-3 w-3 text-[var(--ld-text-secondary)]" />
                      <span className="font-medium text-[var(--ld-text)]">
                        {isMaria ? "MariaDB" : "MySQL"} {item.info.version.raw}
                      </span>
                      <span className="text-[var(--ld-text-secondary)]">
                        ({item.info.source_label})
                      </span>
                    </div>
                    <span className="text-[11px] text-[var(--ld-text-secondary)]">
                      {isMaria ? "Read-only (MariaDB not managed)" : "Read-only"}
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
