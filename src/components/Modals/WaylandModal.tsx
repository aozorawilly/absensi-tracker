import { useState } from "react";

interface WaylandModalProps {
  onClose: () => void;
}

export const WaylandModal: React.FC<WaylandModalProps> = ({ onClose }) => {
  const [neverShowWayland, setNeverShowWayland] = useState(false);
  const [showFaq, setShowFaq] = useState(false);

  return (
    <div className="modal-overlay" style={{
      position: 'fixed', top: 0, left: 0, right: 0, bottom: 0,
      background: 'rgba(0,0,0,0.6)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1100
    }}>
      <div className="modal-content" style={{
        background: 'white', padding: '30px', borderRadius: '12px', width: '500px',
        boxShadow: '0 8px 30px rgba(0,0,0,0.15)', maxHeight: '90vh', overflowY: 'auto'
      }}>
        <h2 style={{
          color: '#d9534f', marginBottom: '15px', textAlign: 'center',
          display: 'flex', alignItems: 'center', justifyContent: 'center',
          gap: '8px', fontSize: '20px'
        }}>
          <svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor">
            <path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-2h2v2zm0-4h-2V7h2v6z" />
          </svg>
          Linux Wayland Detected
        </h2>

        <p style={{ color: '#555', fontSize: '14px', lineHeight: '1.6', marginBottom: '15px' }}>
          Your system is running under a <strong>Wayland</strong> display server. For security reasons,
          Wayland restricts global input monitoring and screenshot capture by default.
        </p>

        {/* Option 1 — Recommended */}
        <div style={{ background: '#f0fdf4', border: '1px solid #86efac', padding: '15px', borderRadius: '6px', marginBottom: '12px' }}>
          <h4 style={{ margin: '0 0 8px 0', fontSize: '14px', color: '#166534', display: 'flex', gap: '6px', alignItems: 'center' }}>
            <span>✅</span>
            Option 1: Easiest &amp; Recommended
          </h4>
          <p style={{ margin: 0, fontSize: '13px', color: '#555', lineHeight: '1.5' }}>
            Log out of Linux now. On the login screen, click the gear icon in the bottom corner,
            select <strong>Ubuntu on Xorg</strong> (or any X11 session), and log back in.
            All tracking features will work fully without any extra configuration.
          </p>
        </div>

        {/* Option 2 — Advanced */}
        <div style={{ background: '#f8f9fa', border: '1px solid #dee2e6', padding: '15px', borderRadius: '6px', marginBottom: '16px' }}>
          <h4 style={{ margin: '0 0 8px 0', fontSize: '14px', color: '#333' }}>
            ⚙️ Option 2: Stay on Wayland (Advanced)
          </h4>
          <p style={{ margin: '0 0 8px 0', fontSize: '13px', color: '#555', lineHeight: '1.5' }}>
            Run the following command in a terminal, then <strong>restart your computer</strong>:
          </p>
          <code style={{
            display: 'block', background: '#e9ecef', padding: '8px 12px', borderRadius: '4px',
            fontSize: '12px', wordBreak: 'break-all', fontFamily: 'monospace', color: '#c7254e',
            marginBottom: '10px'
          }}>
            sudo usermod -a -G input $USER
          </code>

          {/* Honest explanation of what this grants */}
          <div style={{
            background: '#fff3cd', border: '1px solid #ffc107', borderRadius: '4px',
            padding: '10px 12px', fontSize: '12px', color: '#664d03', lineHeight: 1.6
          }}>
            <strong>⚠️ What this command actually grants:</strong>
            <ul style={{ margin: '6px 0 0 0', paddingLeft: '18px' }}>
              <li>
                It adds your user account to the <code>input</code> group on Linux, which gives
                <strong> read access to all input devices on the system</strong> (keyboard, mouse,
                touchpad, etc.) — not just for this app alone.
              </li>
              <li>
                This is the only broadly supported method for global input monitoring on Wayland,
                because Wayland / XDG Desktop Portal does not yet provide a per-app permission
                API equivalent for this use case.
              </li>
              <li>
                If you are not comfortable with this level of access, use <strong>Option 1 (X11)</strong>,
                which requires no extra permissions.
              </li>
            </ul>
          </div>
        </div>

        {/* FAQ — collapsible */}
        <div style={{ marginBottom: '16px' }}>
          <button
            onClick={() => setShowFaq(!showFaq)}
            style={{
              background: 'none', border: 'none', color: '#007bff', fontSize: '13px',
              cursor: 'pointer', padding: 0, textDecoration: 'underline', display: 'flex',
              alignItems: 'center', gap: '4px'
            }}
          >
            <span>{showFaq ? '▼' : '▶'}</span>
            Why does this app need such broad access on Linux?
          </button>
          {showFaq && (
            <div style={{
              marginTop: '8px', background: '#f8f9fa', borderRadius: '6px',
              padding: '12px 14px', fontSize: '13px', color: '#555', lineHeight: 1.7
            }}>
              <p style={{ margin: '0 0 8px 0' }}>
                <strong>Short answer:</strong>
              </p>
              <p style={{ margin: '0 0 6px 0' }}>
                On Windows and macOS, the OS provides official APIs for reading global keyboard/mouse
                activity from specific applications (with user consent). On Linux Wayland, no equivalent
                mechanism exists yet — the only available path is reading directly from device files
                under <code>/dev/input/</code>, which requires membership in the <code>input</code> group.
              </p>
              <p style={{ margin: 0 }}>
                This is a limitation of Wayland's current architecture, not a design choice of
                Absensi Tracker. The Linux community is working toward a proper portal-based solution.
                If your security team has further questions, please escalate to the IT admin.
              </p>
            </div>
          )}
        </div>

        {/* Never show checkbox */}
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '20px' }}>
          <input
            type="checkbox"
            id="neverShowWayland"
            checked={neverShowWayland}
            onChange={(e) => setNeverShowWayland(e.target.checked)}
            style={{ cursor: 'pointer' }}
          />
          <label htmlFor="neverShowWayland" style={{ fontSize: '13px', color: '#666', cursor: 'pointer', userSelect: 'none' }}>
            Don't show this again
          </label>
        </div>

        <button
          onClick={() => {
            if (neverShowWayland) {
              localStorage.setItem("never_show_wayland", "true");
            }
            onClose();
          }}
          style={{
            width: '100%', padding: '12px', background: '#007bff', color: 'white',
            border: 'none', borderRadius: '6px', cursor: 'pointer', fontWeight: 'bold'
          }}
        >
          OK, I Understand &amp; Continue
        </button>
      </div>
    </div>
  );
};
