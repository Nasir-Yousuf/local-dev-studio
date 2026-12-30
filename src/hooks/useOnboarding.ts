import { useState } from "react";
import type { OnboardingStatus } from "../types/ipc";

export function useOnboarding() {
  const [onboardingStatus, setOnboardingStatus] = useState<OnboardingStatus | null>(null);
  const [wizardOpen, setWizardOpen] = useState(false);
  const [wizardStep, setWizardStep] = useState<1 | 2 | 3 | 4>(1);
  const [wizardError, setWizardError] = useState<string | null>(null);
  const [wizardBusy, setWizardBusy] = useState(false);

  function openWizardAt(step: 1 | 2 | 3 | 4) {
    setWizardError(null);
    setWizardStep(step);
    setWizardOpen(true);
  }

  return {
    onboardingStatus,
    setOnboardingStatus,
    wizardOpen,
    setWizardOpen,
    wizardStep,
    setWizardStep,
    wizardError,
    setWizardError,
    wizardBusy,
    setWizardBusy,
    openWizardAt,
  };
}
