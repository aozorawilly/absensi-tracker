import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Organization } from "../types";
import { useAppStore } from "../store/useAppStore";
import { t } from "../utils/i18n";

interface LoginProps {
  onLoginSuccess: (email: string, nickname: string, orgs: Organization[]) => void;
}

export const Login: React.FC<LoginProps> = ({ onLoginSuccess }) => {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [isLoggingIn, setIsLoggingIn] = useState(false);
  const [error, setError] = useState("");
  const language = useAppStore(s => s.language);

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    if (isLoggingIn) return;

    setIsLoggingIn(true);
    setError("");
    
    try {
      const result: any = await invoke("login", { email, password });
      await invoke("write_log", { message: `User logged in: ${email}` });

      // Load organizations
      const orgs: Organization[] = await invoke("get_organizations");

      // Extract user display name
      const user = result.user;
      const metadata = user?.user_metadata || {};
      const nickname = metadata.full_name || metadata.display_name || email.split('@')[0];

      onLoginSuccess(email, nickname, orgs);
    } catch (err: any) {
      setError(t(language, 'login', 'failed'));
      try { await invoke("logout"); } catch (_) {}
      await invoke("write_log", { message: `Login failure: ${String(err)}` });
    } finally {
      setIsLoggingIn(false);
    }
  };

  return (
    <div className="login-container" style={{ display: 'flex', height: '100vh', alignItems: 'center', justifyContent: 'center', background: '#f8f9fa' }}>
      <div className="login-card" style={{ background: 'white', padding: '40px', borderRadius: '8px', boxShadow: '0 4px 12px rgba(0,0,0,0.1)', width: '400px' }}>
        <h1 style={{ marginBottom: '20px', textAlign: 'center' }}>Absensi Tracker</h1>
        <form onSubmit={handleLogin}>
          <div style={{ marginBottom: '15px' }}>
            <label style={{ display: 'block', fontSize: '12px', color: '#666' }}>{t(language, 'login', 'email')}</label>
            <input
              type="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              style={{ width: '100%', padding: '10px', border: '1px solid #ddd', borderRadius: '4px' }}
              disabled={isLoggingIn}
              required
            />
          </div>
          <div style={{ marginBottom: '20px' }}>
            <label style={{ display: 'block', fontSize: '12px', color: '#666' }}>{t(language, 'login', 'password')}</label>
            <input
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              style={{ width: '100%', padding: '10px', border: '1px solid #ddd', borderRadius: '4px' }}
              disabled={isLoggingIn}
              required
            />
          </div>
          {error && <p style={{ color: 'red', fontSize: '12px', marginBottom: '15px' }}>{error}</p>}
          <button
            type="submit"
            disabled={isLoggingIn}
            style={{
              width: '100%',
              padding: '12px',
              background: isLoggingIn ? '#ccc' : '#007bff',
              color: 'white',
              border: 'none',
              borderRadius: '4px',
              cursor: isLoggingIn ? 'not-allowed' : 'pointer'
            }}
          >
            {isLoggingIn ? t(language, 'login', 'checking') : t(language, 'login', 'button')}
          </button>
        </form>
      </div>
    </div>
  );
};
