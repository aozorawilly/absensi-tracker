export const OfflineIndicator: React.FC = () => {
  return (
    <div style={{
      position: "fixed",
      bottom: 16,
      right: 16,
      background: "#dc3545",
      color: "white",
      padding: "8px 16px",
      borderRadius: "20px",
      boxShadow: "0 2px 8px rgba(0,0,0,0.2)",
      fontSize: "12px",
      fontWeight: "bold",
      zIndex: 9999,
      display: "flex",
      alignItems: "center",
      gap: "8px"
    }}>
      <style>{`
        @keyframes offline-pulse {
          0% { opacity: 0.4; }
          50% { opacity: 1; }
          100% { opacity: 0.4; }
        }
      `}</style>
      <span style={{
        width: 8,
        height: 8,
        borderRadius: "50%",
        background: "#fff",
        display: "inline-block",
        animation: "offline-pulse 1.5s infinite"
      }}></span>
      Mode Offline
    </div>
  );
};
