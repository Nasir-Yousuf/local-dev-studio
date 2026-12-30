import { useState } from "react";

export interface BundledErrorState {
  errors: string[];
  remediation: string;
}

export function useNotifications(dataRootMissing: boolean) {
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [bundledError, setBundledError] = useState<BundledErrorState | null>(null);
  const [notifOpen, setNotifOpen] = useState(false);

  const notifCount =
    (error ? 1 : 0) +
    (bundledError ? 1 : 0) +
    (notice ? 1 : 0) +
    (dataRootMissing ? 1 : 0);

  return {
    error,
    setError,
    notice,
    setNotice,
    bundledError,
    setBundledError,
    notifOpen,
    setNotifOpen,
    notifCount,
  };
}
