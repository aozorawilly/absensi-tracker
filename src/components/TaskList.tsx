import React, { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TaskModel } from "../types";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { t } from "../utils/i18n";

import { useAppStore } from "../store/useAppStore";

interface TaskListProps {
    onTaskSelect: (id: number | null) => void;
    projectName: string;
    onToggleTracking: () => void;
    onLogout: () => void;
    onQuit: () => void;
    onPreferences: () => void;
    onProjectNavigate?: (orgId: number, projId: number) => void;
}

export function TaskList({
    onTaskSelect, projectName, onToggleTracking,
    onLogout, onQuit, onPreferences, onProjectNavigate
}: TaskListProps) {
    const {
        tasks,
        selectedTaskId,
        isTracking,
        userNickname,
        email: userEmail,
        selectedProjectId,
        setTasks: onTasksChange,
        recentProjects,
        language
    } = useAppStore();

    const [showMenu, setShowMenu] = useState(false);
    const [searchInputValue, setSearchInputValue] = useState("");
    const [searchActive, setSearchActive] = useState("");
    const [isSearching, setIsSearching] = useState(false);

    useEffect(() => {
        setIsSearching(true);
        const handler = setTimeout(() => {
            setSearchActive(searchInputValue);
            setIsSearching(false);
        }, 600); // 600ms debounce
        return () => clearTimeout(handler);
    }, [searchInputValue]);
    const [newTaskName, setNewTaskName] = useState("");
    const [showCreateModal, setShowCreateModal] = useState(false);
    const [editingTaskId, setEditingTaskId] = useState<number | null>(null);
    const [editingName, setEditingName] = useState("");
    const [taskNameWidth, setTaskNameWidth] = useState(500);
    const [isResizingCol, setIsResizingCol] = useState(false);
    const [sortBy, setSortBy] = useState<'name' | 'created_at'>('created_at');
    const [sortDir, setSortDir] = useState<'asc' | 'desc'>('desc');
    const menuRef = useRef<HTMLDivElement>(null);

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

    const handleCreateClick = async () => {
        if (!selectedProjectId) {
            try {
                await message(t(language, 'tasks', 'validationMsg'), { title: t(language, 'tasks', 'validationTitle'), kind: "warning" });
            } catch {
                window.alert(t(language, 'tasks', 'validationMsg'));
            }
            return;
        }
        if (!newTaskName.trim()) {
            setShowCreateModal(true);
            return;
        }
        try {
            const newTask: TaskModel = await invoke("create_task", { name: newTaskName, projectId: selectedProjectId });
            if (onTasksChange) onTasksChange([...tasks, newTask]);
            setNewTaskName("");
        } catch (err) {
            try {
                await message(`${t(language, 'tasks', 'failedToCreate')} ${String(err)}`, { title: t(language, 'tasks', 'createTaskFailed'), kind: "error" });
            } catch {
                window.alert(`${t(language, 'tasks', 'failedToCreate')} ${String(err)}`);
            }
        }
    };

    const handleSaveEdit = async () => {
        if (editingTaskId && editingName.trim()) {
            try {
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
            const confirmed = await ask(t(language, 'tasks', 'deleteTaskPrompt').replace('{taskName}', taskName), {
                title: t(language, 'tasks', 'confirmDelete'),
                kind: 'warning',
            });
            if (!confirmed) return;

            await invoke("delete_task", { taskId });
            if (onTasksChange) onTasksChange(tasks.filter(t => t.id !== taskId));
            if (selectedTaskId === taskId) onTaskSelect(null);
        } catch (err) {
            console.error(err);
            const errorMsg = String(err);
            let userFriendlyMsg = errorMsg;
            if (errorMsg.includes("409 Conflict") || errorMsg.includes("Foreign key")) {
                userFriendlyMsg = "Tidak dapat menghapus Task. Task ini tidak bisa dihapus karena sudah memiliki rekaman jam kerja yang terikat di dalamnya.";
            }

            try {
                await message(userFriendlyMsg, { title: 'Penghapusan Ditolak', kind: 'error' });
            } catch {
                alert(userFriendlyMsg);
            }

            invoke("write_log", { message: `Task Delete Error: ${err}` }).catch(console.error);
        }
    };

    const handleStartEdit = (t: TaskModel) => {
        setEditingTaskId(t.id);
        setEditingName(t.name);
    };

    const handleCheckUpdate = async () => {
        try {
            const update = await check();
            if (update) {
                const confirmed = await ask(
                    t(language, 'tasks', 'updateAvailableMsg').replace('{version}', update.version).replace('{body}', update.body || 'Minor update'),
                    { title: t(language, 'tasks', 'updateAvailable'), kind: 'info', okLabel: t(language, 'tasks', 'yesInstall'), cancelLabel: t(language, 'tasks', 'later') }
                );
                if (confirmed) {
                    await update.downloadAndInstall();
                    await relaunch();
                }
            } else {
                await message(t(language, 'tasks', 'latestVersion'), { title: t(language, 'tasks', 'noUpdate'), kind: 'info' });
            }
        } catch (error) {
            console.error("Update check failed:", error);
            try {
                await message(`Failed to check for updates: ${error}\n\nNote: The update feature only works in production builds (Installer), not in development mode.`, { title: 'Update Check Failed', kind: 'error' });
            } catch (innerError) {
                console.error("Failed to show error dialog:", innerError);
            }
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

    useEffect(() => {
        const handleClickOutside = (event: MouseEvent) => {
            if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
                setShowMenu(false);
            }
        };
        if (showMenu) {
            document.addEventListener("mousedown", handleClickOutside);
        }
        return () => {
            document.removeEventListener("mousedown", handleClickOutside);
        };
    }, [showMenu]);

    const formatDate = (dateStr?: string | null) => {
        if (!dateStr) return "-";
        try {
            const d = new Date(dateStr);
            const day = d.getDate().toString().padStart(2, '0');
            const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            const monthName = months[d.getMonth()];
            const year = d.getFullYear();
            const hours = d.getHours().toString().padStart(2, '0');
            const minutes = d.getMinutes().toString().padStart(2, '0');
            return `${day} ${monthName} ${year} (${hours}:${minutes})`;
        } catch (e) {
            return dateStr;
        }
    };

    return (
        <div className="main-tasks">
            <header className="tasks-header">
                <div className="header-info">
                    <h1>{t(language, 'tasks', 'header')}</h1>
                    <p>{projectName || t(language, 'tasks', 'noProjectSelected')}</p>
                </div>
                <div className="header-actions">
                    <div className="search-container">
                        <input
                            type="text"
                            placeholder={t(language, 'tasks', 'searchTasks')}
                            value={searchInputValue}
                            onChange={(e) => setSearchInputValue(e.target.value)}
                        />
                        <div className="search-icon">
                            {isSearching ? (
                                <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" className="spinner-icon">
                                    <circle cx="12" cy="12" r="10" strokeOpacity="0.25" />
                                    <path d="M12 2v4M12 18v4M2 12h4M18 12h4" strokeOpacity="0.8">
                                        <animateTransform attributeName="transform" type="rotate" from="0 12 12" to="360 12 12" dur="1s" repeatCount="indefinite"/>
                                    </path>
                                </svg>
                            ) : (
                                <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor">
                                    <path d="M15.5 14h-.79l-.28-.27A6.471 6.471 0 0016 9.5 6.5 6.5 0 109.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z" />
                                </svg>
                            )}
                        </div>
                    </div>
                    <div className="action-menu-container" ref={menuRef}>
                        <button className="more-btn" onClick={() => setShowMenu(!showMenu)}>⋮</button>
                        {showMenu && (
                            <div className="action-dropdown" onClick={() => setShowMenu(false)}>
                                <div className="menu-item" onClick={() => { onToggleTracking(); setShowMenu(false); }}>
                                    {isTracking ? t(language, 'tasks', 'stopWorking') : t(language, 'tasks', 'startWorking')}
                                </div>
                                {/* "Add Time Note" dan "Open Timer" disembunyikan — belum diimplementasikan */}
                                <div className="menu-divider" />
                                <div className="menu-item-info">{t(language, 'tasks', 'recentProjects')}</div>
                                {recentProjects && recentProjects.length > 0 ? (
                                    recentProjects.map(rp => (
                                        <div
                                            key={rp.id}
                                            className="menu-item"
                                            onClick={() => { onProjectNavigate?.(rp.organization_id, rp.id); setShowMenu(false); }}
                                            title={`${rp.org_name} — ${rp.name}`}
                                        >
                                            <span className="recent-proj-text">{rp.org_name} — {rp.name}</span>
                                        </div>
                                    ))
                                ) : (
                                    <div className="menu-item-info disabled">{t(language, 'tasks', 'noRecentProjects')}</div>
                                )}
                                <div className="menu-divider" />
                                <div className="menu-user-info">
                                    <div className="signed-in-label">{t(language, 'tasks', 'signedInAs')} {userNickname}</div>
                                    <div className="user-email-text">{userEmail}</div>
                                </div>
                                <div className="menu-item" onClick={() => { onLogout(); setShowMenu(false); }}>{t(language, 'tasks', 'signOut')}</div>
                                <div className="menu-divider" />
                                <div className="menu-item" onClick={() => { onPreferences(); setShowMenu(false); }}>{t(language, 'tasks', 'preferences')}</div>
                                <div className="menu-item" onClick={() => { handleCheckUpdate(); setShowMenu(false); }}>{t(language, 'tasks', 'checkUpdates')}</div>
                                <div className="menu-divider" />
                                <div className="menu-item danger" onClick={() => { onQuit(); setShowMenu(false); }}>{t(language, 'tasks', 'quit')}</div>
                            </div>
                        )}
                    </div>
                </div>
            </header>

            <div className="task-input-container">
                <input
                    type="text"
                    placeholder={t(language, 'tasks', 'createTask')}
                    value={newTaskName}
                    onChange={(e) => setNewTaskName(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && handleCreateClick()}
                />
                <button className="add-btn" onClick={handleCreateClick}>+</button>
            </div>

            <div className="task-list-header-row" style={{ gridTemplateColumns: `minmax(150px, ${taskNameWidth}px) 140px 100px` }}>
                <div className="header-col-task">
                    <button className="sort-header-btn" onClick={() => toggleSort('name')}>
                        {t(language, 'tasks', 'task')} {sortArrow('name')}
                    </button>
                    <div className="col-resizer" onMouseDown={handleColMouseDown} />
                </div>
                <div className="header-col-created">
                    <button className="sort-header-btn" onClick={() => toggleSort('created_at')}>
                        {t(language, 'tasks', 'createdAt')} {sortArrow('created_at')}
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
                        <p>{searchActive ? t(language, 'tasks', 'noTaskMatch') : t(language, 'tasks', 'noTaskAssigned')}</p>
                    </div>
                ) : (
                    <div className="task-items">
                        {sortedTasks.map(task => {
                            return (
                                <div
                                    key={task.id}
                                    className={`task-row ${selectedTaskId === task.id ? 'selected' : ''}`}
                                    onClick={() => onTaskSelect(selectedTaskId === task.id ? null : task.id)}
                                >
                                    <div className="task-row-content" style={{ gridTemplateColumns: `minmax(150px, ${taskNameWidth}px) 140px 100px` }}>
                                        <div className="task-col-name">
                                            <button
                                                className={`inline-play-btn ${isTracking && selectedTaskId === task.id ? 'active' : ''}`}
                                                onClick={(e) => {
                                                    e.stopPropagation();
                                                    if (selectedTaskId !== task.id) onTaskSelect(task.id);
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
                            <h3>{t(language, 'tasks', 'addTaskTo')} {projectName}</h3>
                            <button className="close-x" onClick={() => setShowCreateModal(false)}>&times;</button>
                        </div>
                        <div className="modal-body">
                            <div className="modal-form-group">
                                <label>{t(language, 'tasks', 'taskName')}:</label>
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
                            <button className="cancel-btn" onClick={() => setShowCreateModal(false)}>{t(language, 'tasks', 'cancel')}</button>
                            <button className="done-btn" onClick={() => { handleCreateClick(); setShowCreateModal(false); }}>{t(language, 'tasks', 'done')}</button>
                        </div>
                    </div>
                </div>
            )}
        </div>
    );
}
