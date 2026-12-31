import { useCallback, useState } from "react";

const STORAGE_KEY = "localdev.showTechnicalDetails";

export function useTechnicalDetails() {
  const [showTechnicalDetails, setShowTechnicalDetailsState] = useState<boolean>(() => {
    try {
      return localStorage.getItem(STORAGE_KEY) === "true";
    } catch {
      return false;
    }
  });

  const setShowTechnicalDetails = useCallback((next: boolean) => {
    setShowTechnicalDetailsState(next);
    try {
      localStorage.setItem(STORAGE_KEY, next ? "true" : "false");
    } catch {
      /* ignore storage errors */
    }
  }, []);

  const toggleTechnicalDetails = useCallback(() => {
    setShowTechnicalDetailsState((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(STORAGE_KEY, next ? "true" : "false");
      } catch {
        /* ignore storage errors */
      }
      return next;
    });
  }, []);

  return {
    showTechnicalDetails,
    setShowTechnicalDetails,
    toggleTechnicalDetails,
  };
}
