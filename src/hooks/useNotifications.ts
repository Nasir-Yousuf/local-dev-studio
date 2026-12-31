import { useState } from "react";

export interface BundledErrorState {
  errors: string[];
  remediation: string;
}

export interface NoticeAction {
  label: string;
  onClick: () => void | Promise<void>;
}

export function useNotifications(dataRootMissing: boolean) {
  const [error, setError] = useState<string | null>(null);
  const [notice, setNoticeRaw] = useState<string | null>(null);
  const [noticeAction, setNoticeAction] = useState<NoticeAction | null>(null);
  const [bundledError, setBundledError] = useState<BundledErrorState | null>(null);
  const [notifOpen, setNotifOpen] = useState(false);

  function setNotice(next: string | null, action: NoticeAction | null = null) {
    setNoticeRaw(next);
    setNoticeAction(next ? action : null);
  }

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
    noticeAction,
    setNoticeAction,
    bundledError,
    setBundledError,
    notifOpen,
    setNotifOpen,
    notifCount,
  };
}
