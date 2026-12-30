import { ArrowRight, CheckCircle2, Circle, AlertTriangle } from "lucide-react";
import type { ProjectSummaryView } from "../../types/projects";

type StepTone = "ready" | "pending" | "missing";

function StepPill({
  label,
  detail,
  tone,
}: {
  label: string;
  detail: string;
  tone: StepTone;
}) {
  const cls =
    tone === "ready"
      ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
      : tone === "pending"
        ? "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300"
        : "border-[var(--ld-border)] bg-[var(--ld-bg-subtle)] text-[var(--ld-text-muted)]";
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10.5px] font-medium ${cls}`}
      title={detail}
    >
      {tone === "ready" ? (
        <CheckCircle2 className="h-2.5 w-2.5 shrink-0" />
      ) : tone === "pending" ? (
        <AlertTriangle className="h-2.5 w-2.5 shrink-0" />
      ) : (
        <Circle className="h-2.5 w-2.5 shrink-0" />
      )}
      <span>{label}</span>
    </span>
  );
}

export function ProjectHealthStrip({
  project,
  compact = false,
}: {
  project: ProjectSummaryView;
  compact?: boolean;
}) {
  const phpTone: StepTone = !project.php_runtime_id
    ? "missing"
    : project.health_status === "php_incompatible" || project.health_status === "runtime_missing"
      ? "pending"
      : "ready";
  const dbTone: StepTone = project.db_name
    ? project.has_db_credential
      ? "ready"
      : "pending"
    : "missing";
  const domainTone: StepTone =
    project.vhost_enabled && project.domain_state === "Active"
      ? "ready"
      : project.domain
        ? "pending"
        : "missing";

  return (
    <div
      className={`inline-flex flex-wrap items-center ${compact ? "gap-1" : "gap-1.5"}`}
      aria-label={`Project health strip for ${project.name}: PHP ${phpTone}, Database ${dbTone}, Domain ${domainTone}`}
    >
      <StepPill
        label="PHP"
        detail={project.php_runtime_id ?? "No PHP runtime assigned"}
        tone={phpTone}
      />
      <ArrowRight className="h-2.5 w-2.5 text-slate-400" aria-hidden="true" />
      <StepPill
        label="Database"
        detail={project.db_name ? `DB: ${project.db_name}` : "SQLite default or MySQL not linked"}
        tone={dbTone}
      />
      <ArrowRight className="h-2.5 w-2.5 text-slate-400" aria-hidden="true" />
      <StepPill
        label=".test Domain"
        detail={project.domain ? `${project.domain} (${project.domain_state ?? "pending"})` : "No .test domain configured"}
        tone={domainTone}
      />
    </div>
  );
}
