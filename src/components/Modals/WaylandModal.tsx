import { useState } from "react";

interface WaylandModalProps {
  onClose: () => void;
}

export const WaylandModal: React.FC<WaylandModalProps> = ({ onClose }) => {
  const [neverShowWayland, setNeverShowWayland] = useState(false);

  return (
    <div className="modal-overlay" style={{
      position: 'fixed', top: 0, left: 0, right: 0, bottom: 0,
      background: 'rgba(0,0,0,0.6)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1100
    }}>
      <div className="modal-content" style={{
        background: 'white', padding: '30px', borderRadius: '12px', width: '480px', boxShadow: '0 8px 30px rgba(0,0,0,0.15)'
      }}>
        <h2 style={{ color: '#d9534f', marginBottom: '15px', textAlign: 'center', display: 'flex', alignItems: 'center', justifyContent: 'center', gap: '8px', fontSize: '20px' }}>
          <svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor"><path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-2h2v2zm0-4h-2V7h2v6z" /></svg>
          Linux Wayland Terdeteksi
        </h2>
        <p style={{ color: '#555', fontSize: '14px', lineHeight: '1.6', marginBottom: '15px' }}>
          Sistem mendeteksi Anda menggunakan lingkungan grafis <strong>Wayland</strong>. Demi alasan keamanan, Wayland memblokir fitur pelacakan aktivitas global (keyboard/mouse, screenshot, dan URL).
        </p>

        <div style={{ background: '#f8f9fa', padding: '15px', borderRadius: '6px', marginBottom: '15px' }}>
          <h4 style={{ margin: '0 0 8px 0', fontSize: '14px', color: '#333' }}>Opsi 1: Paling Mudah & Direkomendasikan</h4>
          <p style={{ margin: 0, fontSize: '13px', color: '#666', lineHeight: '1.5' }}>
            Logout dari Linux sekarang. Pada halaman login, klik ikon gerigi di pojok bawah, pilih <strong>Ubuntu on Xorg</strong> (atau sesi X11), lalu masuk kembali.
          </p>
        </div>

        <div style={{ background: '#f8f9fa', padding: '15px', borderRadius: '6px', marginBottom: '20px' }}>
          <h4 style={{ margin: '0 0 8px 0', fontSize: '14px', color: '#333' }}>Opsi 2: Tetap Gunakan Wayland</h4>
          <p style={{ margin: '0 0 8px 0', fontSize: '13px', color: '#666', lineHeight: '1.5' }}>
            Jalankan perintah berikut di terminal Anda untuk mengizinkan pelacakan input, kemudian restart komputer Anda:
          </p>
          <code style={{ display: 'block', background: '#e9ecef', padding: '8px', borderRadius: '4px', fontSize: '12px', wordBreak: 'break-all', fontFamily: 'monospace', color: '#c7254e' }}>
            sudo usermod -a -G input $USER
          </code>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '20px' }}>
          <input
            type="checkbox"
            id="neverShowWayland"
            checked={neverShowWayland}
            onChange={(e) => setNeverShowWayland(e.target.checked)}
            style={{ cursor: 'pointer' }}
          />
          <label htmlFor="neverShowWayland" style={{ fontSize: '13px', color: '#666', cursor: 'pointer', userSelect: 'none' }}>
            Jangan tunjukkan pesan ini lagi (Never show this again)
          </label>
        </div>

        <button
          onClick={() => {
            if (neverShowWayland) {
              localStorage.setItem("never_show_wayland", "true");
            }
            onClose();
          }}
          style={{ width: '100%', padding: '12px', background: '#007bff', color: 'white', border: 'none', borderRadius: '6px', cursor: 'pointer', fontWeight: 'bold' }}
        >
          OK, Saya Mengerti & Lanjutkan
        </button>
      </div>
    </div>
  );
};
