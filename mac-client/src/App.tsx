import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { DualPaneLayout } from "./components/DualPaneLayout";
import { useFileStore } from "./stores/fileStore";
import {
  AdbStatus,
  AgentStatus,
  ConnectedDevice,
  TransferProgress,
} from "./types";

export function App() {
  const setDevices = useFileStore((s) => s.setDevices);
  const setAdbStatus = useFileStore((s) => s.setAdbStatus);
  const setAgentStatus = useFileStore((s) => s.setAgentStatus);
  const upsertTransfer = useFileStore((s) => s.upsertTransfer);

  useEffect(() => {
    invoke<AdbStatus>("get_adb_status")
      .then((status) => setAdbStatus(status))
      .catch(() => {});

    invoke<AgentStatus>("get_agent_status")
      .then((status) => setAgentStatus(status))
      .catch(() => {});

    invoke<ConnectedDevice[]>("get_connected_devices")
      .then((devs) => setDevices(devs))
      .catch(() => {});

    const unlistenDevices = listen<ConnectedDevice[]>(
      "usb-devices-changed",
      (event) => {
        setDevices(event.payload);
      }
    );

    const unlistenAdb = listen<AdbStatus>("adb-status-changed", (event) => {
      setAdbStatus(event.payload);
    });

    const unlistenAgent = listen<AgentStatus>("usb-agent-status", (event) => {
      setAgentStatus(event.payload);
    });

    const unlistenTransfer = listen<TransferProgress>(
      "transfer-progress",
      (event) => {
        upsertTransfer(event.payload);
      }
    );

    return () => {
      unlistenDevices.then((fn) => fn());
      unlistenAdb.then((fn) => fn());
      unlistenAgent.then((fn) => fn());
      unlistenTransfer.then((fn) => fn());
    };
  }, [setDevices, setAdbStatus, setAgentStatus, upsertTransfer]);

  return <DualPaneLayout />;
}

export default App;
