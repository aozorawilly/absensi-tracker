import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";

interface PreferencesModalProps {
  onClose: () => void;
}

export const PreferencesModal: React.FC<PreferencesModalProps> = ({ onClose }) => {
  const [activePrefTab, setActivePrefTab] = useState<"general" | "data" | "automations" | "network" | "about">("general");
  const [launchOnStartup, setLaunchOnStartup] = useState(true);
  const [startMinimized, setStartMinimized] = useState(false);
  const [minToTray, setMinToTray] = useState(true);
  // const [extStatus, setExtStatus] = useState<{ paired: boolean; last_url: string | null } | null>(null);
  const [appVersion, setAppVersion] = useState<string>("...");

  /*
  const fetchExtStatus = useCallback(async () => {
    try {
      const s = await invoke<{ paired: boolean; last_url: string | null }>("check_extension_status");
      setExtStatus(s);
    } catch {
      setExtStatus({ paired: false, last_url: null });
    }
  }, []);
  */

  useEffect(() => {
    // Load version from Cargo.toml via Tauri runtime (stays in sync automatically)
    getVersion().then(setAppVersion).catch(() => setAppVersion("unknown"));

    invoke("get_launch_on_startup")
      .then((val: any) => setLaunchOnStartup(val))
      .catch(err => console.error(err));
    invoke("get_start_minimized")
      .then((val: any) => setStartMinimized(val))
      .catch(err => console.error(err));
    invoke("get_minimize_to_tray")
      .then((val: any) => setMinToTray(val))
      .catch(err => console.error(err));
  }, []);

  // Poll extension status when the "data" tab is active
  /*
  useEffect(() => {
    if (activePrefTab === "data") {
      void fetchExtStatus();
      const interval = setInterval(() => void fetchExtStatus(), 4000);
      return () => clearInterval(interval);
    }
  }, [activePrefTab, fetchExtStatus]);
  */

  const handleLaunchOnStartupToggle = async (val: boolean) => {
    setLaunchOnStartup(val);
    await invoke("set_launch_on_startup", { enable: val });
  };

  const handleStartMinimizedToggle = async (val: boolean) => {
    setStartMinimized(val);
    await invoke("set_start_minimized", { enable: val });
  };

  return (
    <div className="modal-overlay" style={{
      position: 'fixed', top: 0, left: 0, right: 0, bottom: 0,
      background: 'rgba(0,0,0,0.5)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1000
    }}>
      <div className="modal-content" style={{
        background: 'white', padding: '0', borderRadius: '8px', width: '550px', display: 'flex', flexDirection: 'column', overflow: 'hidden'
      }}>
        {/* Modal Header */}
        <div style={{ padding: '20px 24px', borderBottom: '1px solid #eee', display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <h2 style={{ color: '#333', fontSize: '18px', margin: 0, fontWeight: 'bold' }}>Preferences</h2>
          <button
            onClick={onClose}
            style={{ background: 'none', border: 'none', fontSize: '20px', cursor: 'pointer', color: '#999' }}
          >
            &times;
          </button>
        </div>

        {/* Tab Bar */}
        <div style={{ display: 'flex', background: '#f8f9fa', borderBottom: '1px solid #eee' }}>
          {["general", "data", "automations", "network", "about"].map((tab) => {
            const isActive = activePrefTab === tab;
            const labels: Record<string, string> = {
              general: "General",
              data: "Data collection",
              automations: "Automations",
              network: "Network",
              about: "About"
            };
            return (
              <button
                key={tab}
                onClick={() => setActivePrefTab(tab as any)}
                style={{
                  flex: 1,
                  padding: '12px 0',
                  border: 'none',
                  background: 'none',
                  borderBottom: isActive ? '3px solid #007bff' : '3px solid transparent',
                  color: isActive ? '#007bff' : '#555',
                  fontWeight: isActive ? 'bold' : 'normal',
                  cursor: 'pointer',
                  fontSize: '13px',
                  outline: 'none',
                  transition: 'all 0.2s',
                  textAlign: 'center'
                }}
              >
                {labels[tab]}
              </button>
            );
          })}
        </div>

        {/* Tab Content Box */}
        <div style={{ padding: '24px', minHeight: '220px', display: 'flex', flexDirection: 'column', justifyContent: 'space-between' }}>
          <div>
            {activePrefTab === "general" && (
              <div>
                <div style={{ marginBottom: '15px', display: 'flex', alignItems: 'center', gap: '10px' }}>
                  <input
                    type="checkbox"
                    id="minToTray"
                    checked={minToTray}
                    onChange={(e) => {
                      setMinToTray(e.target.checked);
                      invoke("set_minimize_to_tray", { enable: e.target.checked }).catch(console.error);
                    }}
                    style={{ width: '16px', height: '16px', cursor: 'pointer' }}
                  />
                  <label htmlFor="minToTray" style={{ fontSize: '14px', color: '#333', cursor: 'pointer', fontWeight: 500 }}>
                    Minimize to Tray on Close
                  </label>
                </div>
                <p style={{ fontSize: '13px', color: '#666', lineHeight: 1.5, margin: '0 0 0 26px' }}>
                  If enabled, closing the main window will hide the application to the system tray instead of exiting immediately.
                </p>
              </div>
            )}

            {activePrefTab === "data" && (
              <div>
                <h3 style={{ fontSize: '15px', color: '#333', margin: '0 0 10px 0', fontWeight: 'bold' }}>Data collection attributes</h3>
                <p style={{ fontSize: '13px', color: '#666', lineHeight: 1.5, margin: '0 0 15px 0' }}>
                  This tracker automatically logs active applications (window title), keyboard &amp; mouse counter levels, and visited URLs.
                </p>
                <p style={{ fontSize: '13px', color: '#666', lineHeight: 1.5, margin: '0 0 20px 0' }}>
                  Screenshots are periodically captured and securely cached on the local drive before uploading.
                </p>

                {/* Extension Status Card */}
                {/* 
                <div style={{ borderTop: '1px solid #eee', paddingTop: '15px' }}>
                  <h4 style={{ fontSize: '14px', color: '#333', margin: '0 0 10px 0', fontWeight: 'bold' }}>Browser Extension</h4>
                  <div style={{
                    display: 'flex', alignItems: 'center', gap: '10px',
                    padding: '10px 14px', borderRadius: '8px',
                    background: extStatus?.paired ? '#f0fdf4' : '#fafafa',
                    border: `1px solid ${extStatus?.paired ? '#86efac' : '#e2e8f0'}`,
                    marginBottom: '8px'
                  }}>
                    <span style={{ fontSize: '18px' }}>
                      {extStatus === null ? '⏳' : extStatus.paired ? '🟢' : '🔴'}
                    </span>
                    <div style={{ flex: 1 }}>
                      <div style={{ fontSize: '13px', fontWeight: 600, color: '#333' }}>
                        {extStatus === null
                          ? 'Checking...'
                          : extStatus.paired
                            ? 'Connected'
                            : 'Not connected'}
                      </div>
                      {extStatus?.last_url && (
                        <div style={{ fontSize: '11px', color: '#888', marginTop: '2px',
                          whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis', maxWidth: '260px' }}>
                          {extStatus.last_url}
                        </div>
                      )}
                    </div>
                  </div>
                  <p style={{ fontSize: '12px', color: '#999', margin: 0, lineHeight: 1.4 }}>
                    Extension sends the active browser URL in real-time. Install via Preferences → Extension.
                  </p>
                </div>
                */}
              </div>
            )}

            {activePrefTab === "automations" && (
              <div>
                <div style={{ marginBottom: '20px' }}>
                  <h4 style={{ fontSize: '14px', color: '#444', margin: '0 0 10px 0', fontWeight: 'bold' }}>Startup behavior</h4>

                  <div style={{ marginBottom: '10px', display: 'flex', alignItems: 'center', gap: '10px' }}>
                    <input
                      type="checkbox"
                      id="launchOnStartup"
                      checked={launchOnStartup}
                      onChange={(e) => handleLaunchOnStartupToggle(e.target.checked)}
                      style={{ width: '16px', height: '16px', cursor: 'pointer' }}
                    />
                    <label htmlFor="launchOnStartup" style={{ fontSize: '14px', color: '#333', cursor: 'pointer' }}>
                      Launch Absensi Tracker on startup
                    </label>
                  </div>

                  <div style={{ marginLeft: '26px', display: 'flex', alignItems: 'center', gap: '10px' }}>
                    <input
                      type="checkbox"
                      id="startMinimized"
                      checked={startMinimized}
                      onChange={(e) => handleStartMinimizedToggle(e.target.checked)}
                      style={{ width: '16px', height: '16px', cursor: 'pointer' }}
                    />
                    <label htmlFor="startMinimized" style={{ fontSize: '14px', color: '#333', cursor: 'pointer' }}>
                      Start minimized
                    </label>
                  </div>
                </div>

                <div style={{ borderTop: '1px solid #eee', paddingTop: '15px' }}>
                  <h4 style={{ fontSize: '14px', color: '#444', margin: '0 0 8px 0', fontWeight: 'bold' }}>Automatic start</h4>
                  <p style={{ fontSize: '13px', color: '#888', margin: 0, fontStyle: 'italic' }}>
                    Coming Soon.
                  </p>
                </div>
              </div>
            )}

            {activePrefTab === "network" && (
              <div>
                <h3 style={{ fontSize: '15px', color: '#333', margin: '0 0 10px 0', fontWeight: 'bold' }}>Network &amp; Proxy</h3>
                <p style={{ fontSize: '13px', color: '#666', lineHeight: 1.5, margin: 0 }}>
                  The client connects directly to endpoints. Proxy auto-configuring is enabled by default.
                </p>
              </div>
            )}

            {activePrefTab === "about" && (
              <div style={{ textAlign: 'center', padding: '10px 0' }}>
                <h3 style={{ fontSize: '18px', color: '#333', margin: '0 0 5px 0', fontWeight: 'bold' }}>Absensi Tracker</h3>
                <p style={{ fontSize: '13px', color: '#888', margin: '0 0 15px 0' }}>v{appVersion} (Tauri 2 Distribution)</p>
                <p style={{ fontSize: '13px', color: '#555', margin: 0 }}>
                  Designed to streamline and automate workplace attendance.
                </p>
                <p style={{ fontSize: '12px', color: '#aaa', margin: '15px 0 0 0' }}>
                  &copy; 2026 UBIG. All Rights Reserved.
                </p>
              </div>
            )}
          </div>

          {/* Close Button Footer */}
          <div style={{ display: 'flex', justifyItems: 'flex-end', justifyContent: 'flex-end', borderTop: '1px solid #eee', marginTop: '20px', paddingTop: '15px' }}>
            <button
              onClick={onClose}
              style={{
                padding: '8px 24px',
                background: '#007bff',
                color: 'white',
                border: 'none',
                borderRadius: '4px',
                cursor: 'pointer',
                fontSize: '14px',
                fontWeight: 500
              }}
            >
              Close
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
