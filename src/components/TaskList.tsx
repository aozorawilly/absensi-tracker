import React, { useState, useEffect } from "react";

interface Task {
    id: number;
    name: string;
    is_completed?: boolean;
    status_name?: string;
    created_at?: string;
}

interface TaskListProps {
    tasks: Task[];
    selectedTaskId: number | null;
    onTaskSelect: (id: number) => void;
    projectName: string;
    isTracking: boolean;
    onToggleTracking: () => void;
    onLogout: () => void;
    onQuit: () => void;
    onPreferences: () => void;
    userEmail: string;
    selectedProjectId?: number | null;
    onTasksChange?: (tasks: Task[]) => void;
    userNickname?: string;
    recentProjects?: any[];
    onProjectNavigate?: (orgId: number, projId: number) => void;
}

export function TaskList({
    tasks, selectedTaskId, onTaskSelect, projectName,
    isTracking, onToggleTracking,
    onLogout, onQuit, onPreferences, userEmail, selectedProjectId, onTasksChange,
    userNickname, recentProjects, onProjectNavigate
}: TaskListProps) {

    const [showMenu, setShowMenu] = useState(false);
    const [searchTemp, setSearchTemp] = useState("");
    const [searchActive, setSearchActive] = useState("");
    const [newTaskName, setNewTaskName] = useState("");
    const [showCreateModal, setShowCreateModal] = useState(false);
    const [editingTaskId, setEditingTaskId] = useState<number | null>(null);
    const [editingName, setEditingName] = useState("");
    const [taskNameWidth, setTaskNameWidth] = useState(500);
    const [isResizingCol, setIsResizingCol] = useState(false);
    const [sortBy, setSortBy] = useState<'name' | 'created_at'>('created_at');
    const [sortDir, setSortDir] = useState<'asc' | 'desc'>('desc');

    const toggleSort = (col: 'name' | 'created_at') => {
        if (sortBy === col) {
            setSortDir(d => d === 'asc' ? 'desc' : 'asc');
        } else {
            setSortBy(col);
            setSortDir('asc');
        }
    };

    const sortArrow = (col: 'name' | 'created_at') => {
        if (sortBy !== col) return <span className="sort-arrow muted">↕</span>;
        return <span className="sort-arrow">{sortDir === 'asc' ? '↑' : '↓'}</span>;
    };

    const filteredTasks = tasks.filter(t =>
        t.name.toLowerCase().includes(searchActive.toLowerCase())
    );

    const sortedTasks = [...filteredTasks].sort((a, b) => {
        const mul = sortDir === 'asc' ? 1 : -1;
        if (sortBy === 'name') {
            return mul * a.name.localeCompare(b.name);
        } else {
            const da = a.created_at ? new Date(a.created_at).getTime() : 0;
            const db = b.created_at ? new Date(b.created_at).getTime() : 0;
            return mul * (da - db);
        }
    });

    const triggerSearch = () => {
        setSearchActive(searchTemp);
    };

    const handleCreateClick = async () => {
        if (!selectedProjectId) {
            alert("Pilih project terlebih dahulu di sidebar.");
            return;
        }
        if (!newTaskName.trim()) {
            setShowCreateModal(true);
            return;
        }
        try {
            const { invoke } = await import("@tauri-apps/api/core");
            const newTask: any = await invoke("create_task", { name: newTaskName, projectId: selectedProjectId });
            if (onTasksChange) onTasksChange([...tasks, newTask]);
            setNewTaskName("");
        } catch (err) {
            alert("Gagal membuat task: " + String(err));
        }
    };

    const handleSaveEdit = async () => {
        if (editingTaskId && editingName.trim()) {
            try {
                const { invoke } = await import("@tauri-apps/api/core");
                await invoke("update_task", { taskId: editingTaskId, name: editingName });
                if (onTasksChange) onTasksChange(tasks.map(t => t.id === editingTaskId ? { ...t, name: editingName } : t));
            } catch (err) { console.error(err); }
        }
        setEditingTaskId(null);
    };

    const handleDeleteTask = async (taskId: number) => {
        const taskToDelete = tasks.find(t => t.id === taskId);
        const taskName = taskToDelete ? taskToDelete.name : "this task";

        try {
            const { ask } = await import("@tauri-apps/plugin-dialog");
            const confirmed = await ask(`Are you sure you want to delete this task: ${taskName}?`, {
                title: 'Confirm Delete',
                kind: 'warning',
            });
            if (!confirmed) return;

            const { invoke } = await import("@tauri-apps/api/core");
            await invoke("delete_task", { taskId });
            if (onTasksChange) onTasksChange(tasks.filter(t => t.id !== taskId));
            if (selectedTaskId === taskId) onTaskSelect(0);
        } catch (err) { console.error(err); }
    };

    const handleStartEdit = (task: Task) => {
        setEditingTaskId(task.id);
        setEditingName(task.name);
    };

    const handleCheckUpdate = async () => {
        try {
            const { check } = await import("@tauri-apps/plugin-updater");
            const { relaunch } = await import("@tauri-apps/plugin-process");
            const { ask, message } = await import("@tauri-apps/plugin-dialog");

            const update = await check();
            if (update) {
                const confirmed = await ask(
                    `Update ${update.version} is available. Release notes: ${update.body}`,
                    { title: 'App Update Available', kind: 'info', okLabel: 'Update Now', cancelLabel: 'Later' }
                );
                if (confirmed) {
                    await update.downloadAndInstall();
                    await relaunch();
                }
            } else {
                await message("You are on the latest version.", { title: 'No Update Found', kind: 'info' });
            }
        } catch (error) {
            console.error("Update check failed:", error);
            try {
                const { message } = await import("@tauri-apps/plugin-dialog");
                await message(`Gagal mengecek update: ${error}. Catatan: Fitur update biasanya hanya berjalan di versi produksi (Installer), bukan saat mode development.`, { title: 'Update Error', kind: 'error' });
            } catch (innerError) {
                console.error("Failed to show error dialog:", innerError);
            }
        }
    };

    const handleResetCache = async () => {
        try {
            const { ask, message } = await import("@tauri-apps/plugin-dialog");
            const confirmed = await ask(
                "Apakah Anda yakin ingin mereset cache timer? Ini akan mengembalikan angka timer hari ini ke 0 jika terjadi kesalahan sinkronisasi.",
                { title: "Reset Timer Cache", kind: "warning" }
            );
            if (confirmed) {
                const { invoke } = await import("@tauri-apps/api/core");
                await invoke("clear_local_cache");
                await message("Cache berhasil dibersihkan. Timer telah direset ke 0.", { title: "Berhasil" });
            }
        } catch (error) {
            console.error("Failed to reset cache:", error);
        }
    };

    const handleColMouseDown = (e: React.MouseEvent) => {
        setIsResizingCol(true);
        e.preventDefault();
    };

    useEffect(() => {
        const handleMouseMove = (e: MouseEvent) => {
            if (!isResizingCol) return;
            const container = document.querySelector('.main-tasks');
            if (container) {
                const rect = container.getBoundingClientRect();
                const newWidth = Math.max(80, e.clientX - rect.left - 16); // 16 is some padding
                setTaskNameWidth(newWidth);
            }
        };

        const handleMouseUp = () => {
            setIsResizingCol(false);
        };

        window.addEventListener("mousemove", handleMouseMove);
        window.addEventListener("mouseup", handleMouseUp);
        return () => {
            window.removeEventListener("mousemove", handleMouseMove);
            window.removeEventListener("mouseup", handleMouseUp);
        };
    }, [isResizingCol]);

    const formatDate = (dateStr?: string) => {
        if (!dateStr) return "-";
        try {
            const d = new Date(dateStr);
            const day = d.getDate().toString().padStart(2, '0');
            const month = (d.getMonth() + 1).toString().padStart(2, '0');
            const year = d.getFullYear();
            const hours = d.getHours().toString().padStart(2, '0');
            const minutes = d.getMinutes().toString().padStart(2, '0');
            return `${day}/${month}/${year} (${hours}:${minutes})`;
        } catch (e) {
            return dateStr;
        }
    };

    return (
        <div className="main-tasks">
            <header className="tasks-header">
                <div className="header-info">
                    <h1>Tasks</h1>
                    <p>{projectName || "Select a project to see tasks"}</p>
                </div>
                <div className="header-actions">
                    <div className="search-container">
                        <input
                            type="text"
                            placeholder="Search Tasks..."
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
                    <div className="action-menu-container">
                        <button className="more-btn" onClick={() => setShowMenu(!showMenu)}>⋮</button>
                        {showMenu && (
                            <div className="action-dropdown" onClick={() => setShowMenu(false)}>
                                <div className="menu-item" onClick={() => { onToggleTracking(); setShowMenu(false); }}>
                                    {isTracking ? "Stop Working" : "Start Working"}
                                </div>
                                <div className="menu-item" onClick={() => setShowMenu(false)}>Add Time Note</div>
                                <div className="menu-item" onClick={() => setShowMenu(false)}>Open Timer</div>
                                <div className="menu-divider" />
                                <div className="menu-item-info">Recent Projects</div>
                                {recentProjects && recentProjects.length > 0 ? (
                                    recentProjects.map(rp => (
                                        <div
                                            key={rp.id}
                                            className="menu-item"
                                            onClick={() => { onProjectNavigate?.(rp.org_id, rp.id); setShowMenu(false); }}
                                            title={`${rp.org_name}'s ${rp.name}`}
                                        >
                                            <span className="recent-proj-text">{rp.org_name}'s {rp.name}</span>
                                        </div>
                                    ))
                                ) : (
                                    <div className="menu-item-info disabled">No recent projects</div>
                                )}
                                <div className="menu-divider" />
                                <div className="menu-user-info">
                                    <div className="signed-in-label">Signed in as {userNickname}</div>
                                    <div className="user-email-text">{userEmail}</div>
                                </div>
                                <div className="menu-item" onClick={() => { onLogout(); setShowMenu(false); }}>Sign Out</div>
                                <div className="menu-divider" />
                                <div className="menu-item" onClick={() => { onPreferences(); setShowMenu(false); }}>Preferences...</div>
                                <div className="menu-item" onClick={() => { handleCheckUpdate(); setShowMenu(false); }}>Check for Updates</div>
                                <div className="menu-item" onClick={() => { handleResetCache(); setShowMenu(false); }}>Reset Tracker Cache</div>
                                <div className="menu-divider" />
                                <div className="menu-item danger" onClick={() => { onQuit(); setShowMenu(false); }}>Quit App</div>
                            </div>
                        )}
                    </div>
                </div>
            </header>

            <div className="task-input-container">
                <input
                    type="text"
                    placeholder="Create a Task"
                    value={newTaskName}
                    onChange={(e) => setNewTaskName(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && handleCreateClick()}
                />
                <button className="add-btn" onClick={handleCreateClick}>+</button>
            </div>

            <div className="task-list-header-row" style={{ gridTemplateColumns: `minmax(150px, ${taskNameWidth}px) 140px 100px` }}>
                <div className="header-col-task">
                    <button className="sort-header-btn" onClick={() => toggleSort('name')}>
                        Task {sortArrow('name')}
                    </button>
                    <div className="col-resizer" onMouseDown={handleColMouseDown} />
                </div>
                <div className="header-col-created">
                    <button className="sort-header-btn" onClick={() => toggleSort('created_at')}>
                        Created {sortArrow('created_at')}
                    </button>
                </div>
                <div className="header-col-actions"></div>
            </div>

            <div className="task-list-container">
                {filteredTasks.length === 0 ? (
                    <div className="empty-state">
                        <svg viewBox="0 0 24 24" width="80" height="80" fill="#e9ecef">
                            <path d="M19 3h-4.18C14.4 1.84 13.3 1 12 1s-2.4.84-2.82 2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-7 0c.55 0 1 .45 1 1s-.45 1-1 1-1-.45-1-1 .45-1 1-1zm2 14H7v-2h7v2zm3-4H7v-2h10v2zm0-4H7V7h10v2z" />
                        </svg>
                        <p>{searchActive ? "No tasks matching search" : "You have no tasks assigned"}</p>
                    </div>
                ) : (
                    <div className="task-items">
                        {sortedTasks.map(task => {
                            return (
                                <div
                                    key={task.id}
                                    className={`task-row ${selectedTaskId === task.id ? 'selected' : ''}`}
                                    onClick={() => onTaskSelect(task.id)}
                                >
                                    <div className="task-row-content" style={{ gridTemplateColumns: `minmax(150px, ${taskNameWidth}px) 140px 100px` }}>
                                        <div className="task-col-name">
                                            <button
                                                className={`inline-play-btn ${isTracking && selectedTaskId === task.id ? 'active' : ''}`}
                                                onClick={(e) => {
                                                    e.stopPropagation();
                                                    onTaskSelect(task.id);
                                                    if (!isTracking) onToggleTracking();
                                                }}
                                            >
                                                {isTracking && selectedTaskId === task.id ? (
                                                    <svg viewBox="0 0 24 24" width="12" height="12" fill="currentColor"><rect x="6" y="6" width="12" height="12" /></svg>
                                                ) : (
                                                    <svg viewBox="0 0 24 24" width="12" height="12" fill="currentColor"><path d="M8 5v14l11-7z" /></svg>
                                                )}
                                            </button>
                                            <div className="task-details">
                                                {editingTaskId === task.id ? (
                                                    <input
                                                        autoFocus
                                                        className="edit-task-input"
                                                        value={editingName}
                                                        onChange={(e) => setEditingName(e.target.value)}
                                                        onBlur={handleSaveEdit}
                                                        onKeyDown={(e) => e.key === 'Enter' && handleSaveEdit()}
                                                        onClick={(e) => e.stopPropagation()}
                                                    />
                                                ) : (
                                                    <span className="task-name" title={task.name}>{task.name}</span>
                                                )}
                                            </div>
                                        </div>
                                        <div className="task-col-created">
                                            <span className="task-date">
                                                {formatDate(task.created_at).replace(/[()]/g, '')}
                                            </span>
                                        </div>
                                        <div className="task-col-actions">
                                            <div className="row-actions">
                                                <button className="row-action-btn edit" title="Edit" onClick={(e) => { e.stopPropagation(); handleStartEdit(task); }}>
                                                    <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><path d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04c.39-.39.39-1.02 0-1.41l-2.34-2.34c-.39-.39-1.02-.39-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z" /></svg>
                                                </button>
                                                <button className="row-action-btn delete" title="Delete" onClick={(e) => { e.stopPropagation(); handleDeleteTask(task.id); }}>
                                                    <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><path d="M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z" /></svg>
                                                </button>
                                            </div>
                                        </div>
                                    </div>
                                </div>
                            );
                        })}

                    </div>
                )}
            </div>
            {showCreateModal && (
                <div className="modal-overlay" onClick={() => setShowCreateModal(false)}>
                    <div className="modal-content-small" onClick={(e) => e.stopPropagation()}>
                        <div className="modal-header">
                            <h3>Add to-do to project {projectName}</h3>
                            <button className="close-x" onClick={() => setShowCreateModal(false)}>&times;</button>
                        </div>
                        <div className="modal-body">
                            <div className="modal-form-group">
                                <label>To-do:</label>
                                <input
                                    autoFocus
                                    type="text"
                                    value={newTaskName}
                                    onChange={(e) => setNewTaskName(e.target.value)}
                                    onKeyDown={(e) => {
                                        if (e.key === 'Enter') {
                                            handleCreateClick();
                                            setShowCreateModal(false);
                                        }
                                    }}
                                />
                            </div>
                        </div>
                        <div className="modal-footer">
                            <button className="cancel-btn" onClick={() => setShowCreateModal(false)}>Cancel</button>
                            <button className="done-btn" onClick={() => { handleCreateClick(); setShowCreateModal(false); }}>Done</button>
                        </div>
                    </div>
                </div>
            )}
        </div>
    );
}
