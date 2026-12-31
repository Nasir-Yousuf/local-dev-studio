import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { hasTauriBridge } from "../../api/client";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderSearch,
  Package,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import type {
  ChecksumAlgorithm,
  DetectedArchive,
  ImportRuntimeRequest,
  OfficialVendorGuide,
  RuntimeArch,
  RuntimeKind,
  RuntimeMetadata,
  VerificationStatus,
} from "../../types/ipc";
import { stripVerbatimPath } from "../../utils/format";

interface RuntimeManagerPanelProps {
  bridgeAvailable?: boolean;
  guides: OfficialVendorGuide[];
  runtimes: RuntimeMetadata[];
  detected: DetectedArchive[];
  busy: boolean;
  onOpenOfficialUrl: (label: string, url: string) => void;
  onImport: (req: ImportRuntimeRequest) => void;
  onValidate: (id: string) => void;
  onRequestRemove: (meta: RuntimeMetadata) => void;
  onRecover: () => void;
  onRescan: () => void;
}

function VerificationBadge({ status }: { status: VerificationStatus }) {
  if (status === "verified") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
        <CheckCircle2 className="h-3 w-3" /> Verified
      </span>
    );
  }
  if (status === "signature_unavailable") {
    return (
      <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
        <AlertTriangle className="h-3 w-3" /> Sig Pending
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
      <AlertTriangle className="h-3 w-3" /> {status.replace(/_/g, " ")}
    </span>
  );
}

export function RuntimeManagerPanel({
  bridgeAvailable = true,
  guides,
  runtimes,
  detected,
  busy,
  onOpenOfficialUrl,
  onImport,
  onValidate,
  onRequestRemove,
  onRecover,
  onRescan,
}: RuntimeManagerPanelProps) {
  const [kind, setKind] = useState<RuntimeKind>("php");
  const [id, setId] = useState("");
  const [version, setVersion] = useState("");
  const [arch, setArch] = useState<RuntimeArch>("x64");
  const [archivePath, setArchivePath] = useState("");
  const [sigPath, setSigPath] = useState("");
  const [algorithm, setAlgorithm] = useState<ChecksumAlgorithm>("sha256");
  const [checksum, setChecksum] = useState("");
  const [allowUnverified, setAllowUnverified] = useState(false);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const actionsDisabled = busy || !bridgeAvailable;
  const desktopOnlyTitle = !bridgeAvailable
    ? "Available only in the LocalDev Studio desktop app"
    : undefined;

  async function pickArchive() {
    if (!bridgeAvailable || !hasTauriBridge()) return;
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Runtime Archives", extensions: ["zip", "phar"] }],
    });
    if (typeof selected === "string") {
      setArchivePath(selected);
    }
  }

  function applyDetected(item: DetectedArchive) {
    setArchivePath(item.path);
    if (item.guessed_kind) setKind(item.guessed_kind);
    const stem = item.filename.replace(/\.(zip|phar)$/i, "");
    if (!id) setId(stem.slice(0, 48));
  }

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    onImport({
      id: id.trim(),
      kind,
      version: version.trim(),
      arch,
      archive_path: archivePath.trim(),
      signature_path: sigPath.trim() || null,
      checksum_algorithm: algorithm,
      expected_checksum: checksum.trim() || null,
      allow_unverified: allowUnverified,
      required_relative_files: [],
      notes: null,
      source: "official_guide",
    });
  }

  return (
    <div className="space-y-4 text-xs">
      {/* Installed Runtimes */}
      <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="flex items-center justify-between border-b border-slate-200 px-3 py-2 dark:border-slate-800">
          <span className="inline-flex items-center gap-1.5 font-semibold">
            <Package className="h-3.5 w-3.5" /> Installed Runtimes ({runtimes.length})
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={onRecover}
              disabled={actionsDisabled}
              title={desktopOnlyTitle}
              className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              <RefreshCw className="h-3 w-3" /> Recover Staging
            </button>
            <button
              type="button"
              onClick={onRescan}
              disabled={actionsDisabled}
              title={desktopOnlyTitle}
              className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              <FolderSearch className="h-3 w-3" /> Rescan Disk
            </button>
          </div>
        </div>

        {runtimes.length === 0 ? (
          <p className="px-3 py-3 text-[11px] text-slate-500 dark:text-slate-400">
            No runtimes imported yet. Use the guided official download links and import form below.
            Imported binaries are never executed automatically.
          </p>
        ) : (
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {runtimes.map((rt) => {
              const expanded = expandedId === rt.id;
              return (
                <div key={rt.id} className="px-3 py-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <button
                      type="button"
                      onClick={() => setExpandedId(expanded ? null : rt.id)}
                      className="flex items-center gap-2 text-left"
                    >
                      <span className="font-medium">{rt.id}</span>
                      <code className="rounded bg-slate-100 px-1 py-0.5 text-[10px] uppercase dark:bg-slate-800">
                        {rt.kind}
                      </code>
                      <span className="text-[11px] text-slate-500">
                        {rt.version} · {rt.arch}
                      </span>
                      <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] dark:bg-slate-800">
                        {rt.install_status}
                      </span>
                      <VerificationBadge status={rt.verification_status} />
                    </button>
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        disabled={actionsDisabled}
                        title={desktopOnlyTitle}
                        onClick={() => onValidate(rt.id)}
                        className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
                      >
                        <ShieldCheck className="h-3 w-3" /> Validate
                      </button>
                      {rt.source !== "external_detected" && (
                        <button
                          type="button"
                          disabled={actionsDisabled}
                          title={desktopOnlyTitle}
                          onClick={() => onRequestRemove(rt)}
                          className="inline-flex items-center gap-1 rounded border border-red-200 px-2 py-0.5 text-[11px] text-red-700 hover:bg-red-50 disabled:opacity-50 dark:border-red-900 dark:text-red-300 dark:hover:bg-red-950/40"
                        >
                          <Trash2 className="h-3 w-3" /> Remove
                        </button>
                      )}
                    </div>
                  </div>
                  {expanded && (
                    <dl className="mt-2 grid grid-cols-[110px_1fr] gap-y-1 rounded bg-slate-50 p-2 font-mono text-[10px] dark:bg-slate-950">
                      <dt className="text-slate-500">Directory</dt>
                      <dd className="break-all">{stripVerbatimPath(rt.install_dir)}</dd>
                      <dt className="text-slate-500">{rt.checksum.algorithm.toUpperCase()}</dt>
                      <dd className="break-all">{rt.checksum.actual}</dd>
                      <dt className="text-slate-500">Signature</dt>
                      <dd>{rt.signature.note}</dd>
                    </dl>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Guided Official Sources */}
      <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div className="border-b border-slate-200 px-3 py-2 font-semibold dark:border-slate-800">
          Step 1 — Official Vendor Download Pages (No Scraping / Hotlinking)
        </div>
        <div className="grid divide-y divide-slate-200 dark:divide-slate-800">
          {guides.map((g) => (
            <div key={g.kind} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
              <div>
                <div className="font-medium">{g.display_name}</div>
                <div className="text-[11px] text-slate-500 dark:text-slate-400">
                  {g.license} · <code>{g.filename_hint}</code>
                </div>
                <div className="text-[10px] text-slate-500">{g.verification_note}</div>
              </div>
              <button
                type="button"
                disabled={!bridgeAvailable}
                title={desktopOnlyTitle}
                onClick={() => onOpenOfficialUrl(g.display_name, g.official_url)}
                className="inline-flex items-center gap-1 rounded border border-slate-300 px-2 py-1 text-[11px] font-medium hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                <ExternalLink className="h-3 w-3" /> Official Page
              </button>
            </div>
          ))}
        </div>
      </section>

      {/* Detected Downloads */}
      {detected.length > 0 && (
        <section className="rounded border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
          <div className="border-b border-slate-200 px-3 py-2 font-semibold dark:border-slate-800">
            Detected Archives in Downloads (Read-Only Scan)
          </div>
          <div className="divide-y divide-slate-200 dark:divide-slate-800">
            {detected.map((d) => (
              <div key={d.path} className="flex items-center justify-between gap-2 px-3 py-1.5">
                <div className="min-w-0">
                  <div className="truncate font-mono text-[11px]">{d.filename}</div>
                  <div className="text-[10px] text-slate-500">
                    {(d.size_bytes / (1024 * 1024)).toFixed(1)} MB
                    {d.guessed_kind ? ` · ${d.guessed_kind}` : ""}
                    {d.has_adjacent_signature ? " · signature file detected" : ""}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => applyDetected(d)}
                  className="shrink-0 rounded border border-slate-300 px-2 py-0.5 text-[11px] hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                >
                  Select
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Import Form */}
      <form
        onSubmit={handleSubmit}
        className="space-y-2.5 rounded border border-slate-200 bg-white p-3 dark:border-slate-800 dark:bg-slate-900"
      >
        <div className="font-semibold">Step 2 — Verify & Import Local Archive</div>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <div>
            <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-kind">
              Type
            </label>
            <select
              id="rt-kind"
              value={kind}
              onChange={(e) => setKind(e.target.value as RuntimeKind)}
              className="w-full rounded border border-slate-300 px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="php">PHP</option>
              <option value="apache">Apache</option>
              <option value="mysql">MySQL</option>
              <option value="composer">Composer</option>
            </select>
          </div>
          <div>
            <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-id">
              Runtime ID
            </label>
            <input
              id="rt-id"
              required
              placeholder="php-8.4.5-nts"
              value={id}
              onChange={(e) => setId(e.target.value)}
              className="w-full rounded border border-slate-300 px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
          <div>
            <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-version">
              Version
            </label>
            <input
              id="rt-version"
              required
              placeholder="8.4.5"
              value={version}
              onChange={(e) => setVersion(e.target.value)}
              className="w-full rounded border border-slate-300 px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
          <div>
            <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-arch">
              Arch
            </label>
            <select
              id="rt-arch"
              value={arch}
              onChange={(e) => setArch(e.target.value as RuntimeArch)}
              className="w-full rounded border border-slate-300 px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="x64">x64</option>
              <option value="x86">x86</option>
            </select>
          </div>
        </div>

        <div>
          <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-archive">
            Archive Path (.zip or .phar)
          </label>
          <div className="flex gap-1.5">
            <input
              id="rt-archive"
              required
              value={archivePath}
              onChange={(e) => setArchivePath(e.target.value)}
              className="flex-1 rounded border border-slate-300 px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
            />
            <button
              type="button"
              disabled={actionsDisabled}
              title={desktopOnlyTitle}
              onClick={() => void pickArchive()}
              className="rounded border border-slate-300 px-2.5 py-1 text-[11px] hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:hover:bg-slate-800"
            >
              Browse…
            </button>
          </div>
        </div>

        <div className="grid grid-cols-[100px_1fr] gap-2">
          <div>
            <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-alg">
              Algorithm
            </label>
            <select
              id="rt-alg"
              value={algorithm}
              onChange={(e) => setAlgorithm(e.target.value as ChecksumAlgorithm)}
              className="w-full rounded border border-slate-300 px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="sha256">SHA-256</option>
              <option value="sha384">SHA-384</option>
            </select>
          </div>
          <div>
            <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-hash">
              Expected Official Checksum (hex)
            </label>
            <input
              id="rt-hash"
              placeholder="Paste official SHA-256 / SHA-384 digest"
              value={checksum}
              onChange={(e) => setChecksum(e.target.value)}
              className="w-full rounded border border-slate-300 px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
        </div>

        <div>
          <label className="mb-0.5 block text-[11px] font-medium" htmlFor="rt-sig">
            Optional Detached Signature (.asc / .sig)
          </label>
          <input
            id="rt-sig"
            value={sigPath}
            onChange={(e) => setSigPath(e.target.value)}
            className="w-full rounded border border-slate-300 px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-950"
          />
        </div>

        <label className="flex items-center gap-2 text-[11px] text-amber-800 dark:text-amber-300">
          <input
            type="checkbox"
            checked={allowUnverified}
            onChange={(e) => setAllowUnverified(e.target.checked)}
          />
          I understand the risk and explicitly allow importing without a checksum match (mismatch is
          still always rejected).
        </label>

        <button
          type="submit"
          disabled={actionsDisabled}
          title={desktopOnlyTitle}
          className="rounded bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-sky-600 dark:hover:bg-sky-500"
        >
          Import Safely into Staging
        </button>
      </form>
    </div>
  );
}
