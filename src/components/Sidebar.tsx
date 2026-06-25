import { useState } from "react";

interface Project {
    id: number;
    name: string;
}

interface Organization {
    id: number;
    name: string;
}

interface SidebarProps {
    organizations: Organization[];
    projects: Project[];
    selectedOrgId: number | null;
    selectedProjectId: number | null;
    onOrgChange: (id: number) => void;
    onProjectChange: (id: number) => void;
    timerDisplay: string;
    isTracking: boolean;
    onToggleTracking: () => void;
    onRefresh: () => void;
    width: number;
}

export function Sidebar({
    organizations,
    projects,
    selectedOrgId,
    selectedProjectId,
    onOrgChange,
    onProjectChange,
    timerDisplay,
    isTracking,
    onToggleTracking,
    onRefresh,
    width
}: SidebarProps) {
    const [searchTemp, setSearchTemp] = useState("");
    const [searchActive, setSearchActive] = useState("");

    const filteredProjects = projects.filter(p =>
        p.name.toLowerCase().includes(searchActive.toLowerCase())
    );

    const triggerSearch = () => {
        setSearchActive(searchTemp);
    };

    const formatProjectTime = (seconds?: number) => {
        if (!seconds) return "0:00";
        const h = Math.floor(seconds / 3600);
        const m = Math.floor((seconds % 3600) / 60);
        if (h > 0) return `${h}:${m.toString().padStart(2, "0")}`;
        return `${m}:00`; // Matches C# style where 0:00 or M:00 is used
    };

    return (
        <aside className="sidebar" style={{ width }}>
            <div className="sidebar-content">
                {/* Timer Box */}
                <div className="timer-box">
                    <div className="timer-display">{timerDisplay}</div>
                    <div className="timer-label">Total tracked today</div>
                </div>

                {/* Start/Stop Button */}
                <div className="action-container">
                    <button
                        className={`play-stop-btn ${isTracking ? 'stopping' : 'starting'}`}
                        onClick={() => onToggleTracking()}
                        disabled={!selectedOrgId || !selectedProjectId}
                    >
                        {isTracking ? (
                            <svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor">
                                <rect x="5" y="5" width="14" height="14" />
                            </svg>
                        ) : (
                            <svg viewBox="0 0 24 24" width="24" height="24" fill="white">
                                <path d="M8 5v14l11-7z" />
                            </svg>
                        )}
                    </button>
                </div>

                {/* Org Selection */}
                <div className={`sidebar-section ${isTracking ? 'disabled' : ''}`}>
                    <label>ORGANIZATION</label>
                    <select
                        disabled={isTracking}
                        value={selectedOrgId || ""}
                        onChange={(e) => onOrgChange(Number(e.target.value))}
                    >
                        <option value="" disabled>Select Organization</option>
                        {organizations.map(org => (
                            <option key={org.id} value={org.id}>{org.name}</option>
                        ))}
                    </select>
                </div>

                {/* Project Selection */}
                <div className={`sidebar-section projects-section ${isTracking ? 'disabled' : ''}`}>
                    <label>PROJECTS</label>
                    <div className="search-container">
                        <input
                            type="text"
                            placeholder="Search projects..."
                            value={searchTemp}
                            onChange={(e) => setSearchTemp(e.target.value)}
                            onKeyDown={(e) => {
                                if (e.key === 'Enter') triggerSearch();
                            }}
                        />
                        <div className="search-icon" onClick={triggerSearch}>
                            <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor">
                                <path d="M15.5 14h-.79l-.28-.27A6.471 6.471 0 0016 9.5 6.5 6.5 0 109.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z" />
                            </svg>
                        </div>
                    </div>
                    <div className="project-list">
                        {filteredProjects.map(project => {
                            return (
                                <div
                                    key={project.id}
                                    className={`project-item ${selectedProjectId === project.id ? 'active' : ''} ${isTracking && selectedProjectId !== project.id ? 'locked' : ''}`}
                                    onClick={() => {
                                        if (isTracking) return;
                                        onProjectChange(project.id);
                                    }}
                                >
                                    <div className="project-item-left">
                                        <button
                                            className={`inline-play-btn ${isTracking && selectedProjectId === project.id ? 'active' : ''}`}
                                            onClick={(e) => {
                                                e.stopPropagation();
                                                if (isTracking && selectedProjectId === project.id) {
                                                    onToggleTracking();
                                                } else if (!isTracking) {
                                                    onProjectChange(project.id);
                                                    onToggleTracking();
                                                }
                                            }}
                                        >
                                            {isTracking && selectedProjectId === project.id ? (
                                                <svg viewBox="0 0 24 24" width="12" height="12" fill="currentColor"><rect x="6" y="6" width="12" height="12" /></svg>
                                            ) : (
                                                <svg viewBox="0 0 24 24" width="12" height="12" fill="currentColor"><path d="M8 5v14l11-7z" /></svg>
                                            )}
                                        </button>
                                        <span>{project.name}</span>
                                    </div>
                                    <span className="project-time">{formatProjectTime((project as any).total_seconds)}</span>
                                </div>
                            );
                        })}

                    </div>
                </div>


                {/* Footer Refresh */}
                <div className="sidebar-footer">
                    <button onClick={onRefresh} className="refresh-btn">
                        <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor">
                            <path d="M17.65 6.35A7.958 7.958 0 0012 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08A5.99 5.99 0 0112 18c-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z" />
                        </svg>
                        <span>Refresh</span>
                    </button>
                </div>
            </div>
        </aside>
    );
}
