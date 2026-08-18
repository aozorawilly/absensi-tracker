import { useState } from 'react';

interface IdleModalProps {
  idleMins: number;
  projectName: string;
  taskName?: string;
  onAction: (result: "keep" | "discard" | "discard_resume" | "stop") => void;
}

export const IdleModal: React.FC<IdleModalProps> = ({ idleMins, projectName, taskName, onAction }) => {
  const [keepIdle, setKeepIdle] = useState(true);

  return (
    <div className="modal-overlay" style={{
      position: 'fixed', top: 0, left: 0, right: 0, bottom: 0,
      background: 'rgba(0,0,0,0.5)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1000
    }}>
      <div className="modal-content" style={{
        background: 'white', borderRadius: '8px', width: '450px', overflow: 'hidden', boxShadow: '0 4px 12px rgba(0,0,0,0.15)'
      }}>
        {/* Title Bar */}
        <div style={{ background: '#1e88e5', padding: '12px 16px' }}>
          <span style={{ color: 'white', fontSize: '14px', fontWeight: '500' }}>Idle time alert</span>
        </div>
        
        {/* Body */}
        <div style={{ padding: '24px' }}>
          {/* Main Box */}
          <div style={{ border: '1px solid #e0e0e0', borderRadius: '6px', padding: '16px', marginBottom: '24px' }}>
            <div style={{ textAlign: 'center', marginBottom: '16px' }}>
              <div style={{ color: '#757575', fontSize: '12px', fontWeight: '600', textTransform: 'uppercase', marginBottom: '8px' }}>
                YOU HAVE BEEN IDLE FOR
              </div>
              <div style={{ fontSize: '32px', fontWeight: 'bold', color: '#333' }}>
                {idleMins} minutes
              </div>
            </div>
            
            {/* Project / Task Row */}
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', paddingTop: '16px', borderTop: '1px solid #e0e0e0' }}>
              <div style={{ fontSize: '13px', color: '#555' }}>
                <div style={{ marginBottom: '4px' }}><strong>Project:</strong> {projectName}</div>
                <div><strong>To-do:</strong> {taskName || '-'}</div>
              </div>
              <button 
                onClick={() => {}} 
                style={{ background: 'none', border: 'none', color: '#1e88e5', fontSize: '13px', cursor: 'pointer', padding: 0 }}
              >
                Reassign time
              </button>
            </div>
          </div>
          
          {/* Radio Buttons */}
          <div style={{ marginBottom: '24px' }}>
            <div style={{ fontSize: '14px', fontWeight: '500', color: '#333', marginBottom: '12px' }}>
              Were you working?
            </div>
            <div style={{ display: 'flex', gap: '24px' }}>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '14px', cursor: 'pointer' }}>
                <input 
                  type="radio" 
                  name="idleAction" 
                  checked={!keepIdle}
                  onChange={() => setKeepIdle(false)}
                />
                No, discard idle time
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '14px', cursor: 'pointer' }}>
                <input 
                  type="radio" 
                  name="idleAction" 
                  checked={keepIdle}
                  onChange={() => setKeepIdle(true)}
                />
                Yes, keep idle time
              </label>
            </div>
          </div>
          
          {/* Action Buttons */}
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '12px' }}>
            <button 
              onClick={() => onAction(keepIdle ? "stop" : "discard")} 
              style={{ padding: '8px 16px', background: 'white', color: '#333', border: '1px solid #ccc', borderRadius: '4px', cursor: 'pointer', fontSize: '14px', fontWeight: '500' }}
            >
              Stop timer
            </button>
            <button 
              onClick={() => onAction(keepIdle ? "keep" : "discard_resume")} 
              style={{ padding: '8px 16px', background: '#1e88e5', color: 'white', border: '1px solid #1e88e5', borderRadius: '4px', cursor: 'pointer', fontSize: '14px', fontWeight: '500' }}
            >
              Resume timer
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
