import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { DualPaneLayout } from "./components/DualPaneLayout";
import { useFileStore } from "./stores/fileStore";
import { ConnectedDevice, TransferProgress } from "./types";

export function App() {
  const setDevices = useFileStore((s) => s.setDevices);
  const upsertTransfer = useFileStore((s) => s.upsertTransfer);

  useEffect(() => {
    invoke<ConnectedDevice[]>("get_connected_devices")
      .then((devs) => setDevices(devs))
      .catch(() => {});

    const unlistenDevices = listen<ConnectedDevice[]>(
      "usb-devices-changed",
      (event) => {
        setDevices(event.payload);
      }
    );

    const unlistenTransfer = listen<TransferProgress>(
      "transfer-progress",
      (event) => {
        upsertTransfer(event.payload);
      }
    );

    return () => {
      unlistenDevices.then((fn) => fn());
      unlistenTransfer.then((fn) => fn());
    };
  }, [setDevices, upsertTransfer]);

  return <DualPaneLayout />;
}

export default App;
