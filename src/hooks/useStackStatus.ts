import { useState } from "react";
import type { StackOperationReport, StackStatus } from "../types/ipc";

export function isServiceRunningState(state: string | undefined): boolean {
  if (!state) return false;
  return state === "Running" || state === "Healthy" || state === "Starting" || state === "Degraded";
}

export function useStackStatus(bridgeAvailable: boolean) {
  const [stackStatus, setStackStatus] = useState<StackStatus | null>(null);
  const [lastStackReport, setLastStackReport] = useState<StackOperationReport | null>(null);

  const nginxUp = bridgeAvailable ? isServiceRunningState(stackStatus?.nginx_state) : false;
  const apacheUp = bridgeAvailable ? isServiceRunningState(stackStatus?.apache_state) : true;
  const mysqlUp = bridgeAvailable ? isServiceRunningState(stackStatus?.mysql_state) : false;

  return {
    stackStatus,
    setStackStatus,
    lastStackReport,
    setLastStackReport,
    nginxUp,
    apacheUp,
    mysqlUp,
  };
}
