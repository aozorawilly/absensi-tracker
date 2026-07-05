import { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Sidebar } from "./components/Sidebar";
import { TaskList } from "./components/TaskList";
import { listen } from "@tauri-apps/api/event";
import { message } from "@tauri-apps/plugin-dialog";
import { log } from "./utils/log";
import { fetchWithRetry } from "./utils/fetchWithRetry";

function App() {
  const [isAuthenticated, setIsAuthenticated] = useState(false);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [isLoggingIn, setIsLoggingIn] = useState(false);
  const [error, setError] = useState("");

  // Data state
  const [organizations, setOrganizations] = useState<any[]>([]);
  const [projects, setProjects] = useState<any[]>([]);
  const [tasks, setTasks] = useState<any[]>([]);
  const [selectedOrgId, setSelectedOrgId] = useState<number | null>(null);
  const [selectedProjectId, setSelectedProjectId] = useState<number | null>(null);
  const [selectedTaskId, setSelectedTaskId] = useState<number | null>(null);
  const [userNickname, setUserNickname] = useState("");
  const [recentProjects, setRecentProjects] = useState<any[]>([]);
  const [isOnline, setIsOnline] = useState(navigator.onLine);

  // Stats state
  const [secondsElapsed, setSecondsElapsed] = useState(0);
  const [isTracking, setIsTracking] = useState(false);
  const [showIdleModal, setShowIdleModal] = useState(false);
  const [showPreferences, setShowPreferences] = useState(false);
  const [minToTray, setMinToTray] = useState(true);
  const [idleMins, setIdleMins] = useState(0);
  const [sidebarWidth, setSidebarWidth] = useState(280);
  const [isResizingSidebar, setIsResizingSidebar] = useState(false);

  const [showWaylandModal, setShowWaylandModal] = useState<boolean>(false);
  const [neverShowWayland, setNeverShowWayland] = useState<boolean>(false);

  const [activePrefTab, setActivePrefTab] = useState<"general" | "data" | "automations" | "network" | "about">("general");
  const [launchOnStartup, setLaunchOnStartup] = useState(true);
  const [startMinimized, setStartMinimized] = useState(false);

  const timerRef = useRef<number | null>(null);
  const orgSwitchSeqRef = useRef(0);

  useEffect(() => {
    // 1. Sidebar resizing logic
    if (isResizingSidebar) {
      const handleMouseMove = (e: MouseEvent) => {
        setSidebarWidth(Math.max(200, Math.min(480, e.clientX)));
      };
      const handleMouseUp = () => setIsResizingSidebar(false);
      window.addEventListener("mousemove", handleMouseMove);
      window.addEventListener("mouseup", handleMouseUp);
      return () => {
        window.removeEventListener("mousemove", handleMouseMove);
        window.removeEventListener("mouseup", handleMouseUp);
      };
    }
  }, [isResizingSidebar]);

  useEffect(() => {
    // 2. Prevent Ctrl+R and F5 reloads
    const handleKeydown = (e: KeyboardEvent) => {
      if ((e.ctrlKey && e.key === 'r') || (e.ctrlKey && e.key === 'R') || e.key === 'F5') {
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", handleKeydown);

    // 3. Auto-login on mount
    const checkSession = async () => {
      log("[Startup] checkSession() called");
      try {
        const session: any = await invoke("get_session");
        if (session && session.authenticated) {
          const metadata = session.user?.user_metadata || {};
          const userEmail = session.user.email;
          const nickname = session.nickname || metadata.full_name || metadata.display_name || userEmail.split('@')[0];
          setEmail(userEmail);
          setUserNickname(nickname);
          log(`[Startup] Session restored: ${userEmail} (nickname: ${nickname})`);
          setIsAuthenticated(true);
          log("[Startup] isAuthenticated → true");
        } else {
          log("[Startup] No valid session found");
        }
      } catch (err) {
        log(`[Startup] checkSession FAILED: ${err}`);
      }
    };
    checkSession();

    // 4. Wayland session detection
    const checkWaylandSession = async () => {
      try {
        const sessType: string = await invoke("get_session_type");
        if (sessType === "wayland") {
          const never = localStorage.getItem("never_show_wayland") === "true";
          if (!never) {
            setShowWaylandModal(true);
          }
        }
      } catch (err) {
        console.error("Failed to check session type:", err);
      }
    };
    checkWaylandSession();

    return () => {
      window.removeEventListener("keydown", handleKeydown);
    };
  }, []);

  const resetSessionState = () => {
    setIsAuthenticated(false);
    setOrganizations([]);
    setProjects([]);
    setTasks([]);
    setSelectedOrgId(null);
    setSelectedProjectId(null);
    setSelectedTaskId(null);
    setSecondsElapsed(0);
    setIsTracking(false);
    setUserNickname("");
    setRecentProjects([]);
  };

  useEffect(() => {
    if (isAuthenticated) {
      invoke("set_active_ids", {
        projectId: selectedProjectId || 0,
        taskId: selectedTaskId || 0
      }).catch(err => console.error("Failed to sync active IDs:", err));
    }
  }, [selectedProjectId, selectedTaskId, isAuthenticated]);

  useEffect(() => {
    if (isAuthenticated) {
      log("[Startup] isAuthenticated=true, triggering fetchOrganizations");
      fetchOrganizations();
    }
  }, [isAuthenticated]);

  useEffect(() => {
    const handleOnline = () => {
      setIsOnline(true);
      if (isAuthenticated) {
        fetchOrganizations();
      }
    };
    const handleOffline = () => {
      setIsOnline(false);
    };
    window.addEventListener("online", handleOnline);
    window.addEventListener("offline", handleOffline);
    return () => {
      window.removeEventListener("online", handleOnline);
      window.removeEventListener("offline", handleOffline);
    };
  }, [isAuthenticated]);

  useEffect(() => {
    const unlistenPrompt = listen<number>("show-idle-prompt", (event) => {
      setIdleMins(event.payload);
      setShowIdleModal(true);
    });
    const unlistenUpdate = listen<number>("update-idle-time", (event) => {
      setIdleMins(event.payload);
    });
    return () => {
      unlistenPrompt.then(f => f());
      unlistenUpdate.then(f => f());
    };
  }, []);

  useEffect(() => {
    if (isTracking) {
      timerRef.current = window.setInterval(() => {
        setSecondsElapsed(prev => prev + 1);
        if (selectedProjectId) {
          setProjects(prev => prev.map(p =>
            p.id === selectedProjectId ? { ...p, total_seconds: (p.total_seconds || 0) + 1 } : p
          ));
        }
      }, 1000);
    } else {
      if (timerRef.current) clearInterval(timerRef.current);
    }
    return () => {
      if (timerRef.current) clearInterval(timerRef.current);
    };
  }, [isTracking, selectedProjectId]);


  const fetchOrganizations = async () => {
    const MAX_RETRIES = 3;
    log(`[Startup] fetchOrganizations() called`);

    // --- Cache-first startup flow ---
    try {
      log("[Startup] Loading cached orgs...");
      const cachedOrgs: any[] = await invoke("get_cached_organizations");
      if (cachedOrgs && cachedOrgs.length > 0) {
        setOrganizations(cachedOrgs);
        log(`[Startup] Loaded ${cachedOrgs.length} cached organizations. Displaying immediately.`);

        const lastSelected: any = await invoke("get_last_selected");
        if (lastSelected && lastSelected.orgId && lastSelected.projectId) {
          const orgExists = cachedOrgs.some(o => o.id === lastSelected.orgId);
          if (orgExists) {
            handleOrgChange(lastSelected.orgId, lastSelected.projectId, cachedOrgs);
          }
        }
      }
    } catch (e) {
      log(`[Startup] Failed to load cached organizations: ${e}`);
    }

    log("[Startup] Fetching fresh orgs from server...");
    try {
      const data = await fetchWithRetry<any[]>(() => invoke("get_organizations"), {
        label: "get_organizations", maxRetries: MAX_RETRIES
      });
      log(`[Startup] get_organizations SUCCESS: received ${data.length} orgs`);
      setOrganizations(data);

      const lastSelected: any = await invoke("get_last_selected");
      if (lastSelected && lastSelected.orgId && lastSelected.projectId) {
        const orgExists = data.some(o => o.id === lastSelected.orgId);
        if (orgExists) {
          log(`[Startup] Restoring last selected org=${lastSelected.orgId} project=${lastSelected.projectId}`);
          handleOrgChange(lastSelected.orgId, lastSelected.projectId, data);
        } else {
          log(`[Startup] Last selected org ${lastSelected.orgId} not found in fetched data`);
        }
      } else {
        log(`[Startup] No last selected org/project to restore`);
      }
    } catch (err) {
      log("[Startup] All retries exhausted.");
      // Only use fallback if organizations state is completely empty
      if (organizations.length === 0) {
        log("[Startup] Organizations empty, attempting lastSelected fallback...");
        try {
          const lastSelected: any = await invoke("get_last_selected");
          if (lastSelected && lastSelected.orgId) {
            setOrganizations([{
              id: lastSelected.orgId,
              name: lastSelected.orgName || "Cached Organization",
              member_id: 0,
            }]);
            setSelectedOrgId(lastSelected.orgId);
            if (lastSelected.projectId) {
              setProjects([{
                id: lastSelected.projectId,
                name: lastSelected.projectName || "Cached Project",
                total_seconds: 0
              }]);
              setSelectedProjectId(lastSelected.projectId);
            }
            log(`[Startup] Fallback applied: org=${lastSelected.orgName}, project=${lastSelected.projectName}`);
          } else {
            log("[Startup] No lastSelected data available for fallback");
          }
        } catch (fallbackErr) {
          log(`[Startup] Fallback failed: ${fallbackErr}`);
        }
      } else {
        log(`[Startup] Keeping existing ${organizations.length} orgs in state`);
      }
    }
  };

  const fetchProjects = async (orgId: number, switchSeq?: number) => {
    try {
      // --- Cache-first logic ---
      try {
        const cachedProjects: any[] = await invoke("get_cached_projects", { orgId });
        if (cachedProjects && cachedProjects.length > 0) {
          const initialCached = cachedProjects.map((p) => ({ ...p, total_seconds: 0 }));
          if (switchSeq === undefined || orgSwitchSeqRef.current === switchSeq) {
            setProjects(initialCached);
            log(`[Startup] Loaded ${cachedProjects.length} cached projects for org ${orgId}.`);
          }
        }
      } catch (e) {
        log(`[Startup] Failed to load cached projects: ${e}`);
      }
      // -------------------------

      const selectedOrg = organizations.find((org) => org.id === orgId);
      const memberId = selectedOrg?.member_id ?? selectedOrg?.memberId ?? null;

      const MAX_RETRIES = 3;
      let data: any[] = [];
      for (let attempt = 1; attempt <= MAX_RETRIES; attempt++) {
        try {
          data = await invoke("get_projects", { orgId, memberId });
          break; // success
        } catch (err) {
          log(`[Startup] get_projects failed attempt ${attempt}/${MAX_RETRIES}: ${err}`);
          if (attempt < MAX_RETRIES) {
            await new Promise(r => setTimeout(r, 2000 * Math.pow(2, attempt - 1)));
          } else {
            throw err;
          }
        }
      }

      // Show projects immediately with 0:00 so list appears right away
      const initialProjects = data.map((p) => ({ ...p, total_seconds: 0 }));
      if (switchSeq !== undefined && orgSwitchSeqRef.current !== switchSeq) return [];
      setProjects(initialProjects);
      // Then update per-project stats in background without blocking UI
      data.forEach(async (p) => {
        try {
          const total_seconds: number = await invoke("get_project_seconds", { projectId: p.id, memberId });
          if (switchSeq !== undefined && orgSwitchSeqRef.current !== switchSeq) return;
          setProjects(prev => prev.map(proj => proj.id === p.id ? { ...proj, total_seconds } : proj));
        } catch {
          // leave at 0
        }
      });
      return initialProjects;
    } catch (err) {
      log(`[Startup] Failed to fetch fresh projects: ${err}`);
      // Do not clear the cache-loaded projects if we fail, so we don't setProjects([])
      return [];
    }
  };



  const fetchTasks = async (projectId: number, switchSeq?: number) => {
    try {
      const data: any[] = await invoke("get_tasks", { projectId });
      if (switchSeq !== undefined && orgSwitchSeqRef.current !== switchSeq) return;
      setTasks(data);
    } catch (err) {
      console.error("Failed to fetch tasks:", err);
    }
  };
  const handleOrgChange = async (orgId: number, targetProjectId?: number, orgsList?: any[]) => {
    if (isTracking) return;
    const switchSeq = orgSwitchSeqRef.current + 1;
    orgSwitchSeqRef.current = switchSeq;

    // 1. Instant UI update
    setSelectedOrgId(orgId);
    setSelectedProjectId(null);
    setSelectedTaskId(null);
    setProjects([]);
    setTasks([]);
    setSecondsElapsed(0); // Reset timer display immediately

    try {
      await invoke("write_log", { message: `Switching to org ${orgId} (Instant Mode)...` });
      const currentOrgs = orgsList || organizations;
      const selectedOrg = currentOrgs.find((org) => org.id === orgId);
      const memberId = selectedOrg?.member_id ?? selectedOrg?.memberId ?? null;

      // START background switch - do NOT await here to keep UI snappy
      const switchPromise = invoke("set_active_org", {
        orgId: orgId,
        currentSeconds: secondsElapsed,
        memberId: memberId
      });

      // Fetch projects in parallel
      const loadedProjectsPromise = fetchProjects(orgId, switchSeq);

      const loadedProjects = await loadedProjectsPromise;
      if (orgSwitchSeqRef.current !== switchSeq) return;

      if (loadedProjects.length > 0) {
        const isProjectValid = targetProjectId && loadedProjects.some(p => p.id === targetProjectId);
        const nextProjectId = isProjectValid ? targetProjectId! : loadedProjects[0].id;
        setSelectedProjectId(nextProjectId);
        fetchTasks(nextProjectId, switchSeq);

        const projectObj = loadedProjects.find(p => p.id === nextProjectId);
        invoke("set_last_selected", {
          orgId: orgId,
          orgName: selectedOrg?.name || "",
          projectId: nextProjectId,
          projectName: projectObj?.name || "",
        }).catch(err => console.error("Failed to save selection:", err));
      }

      // Finalize switch and get precise sync numbers in background
      await switchPromise;
      const syncedSeconds: number = await invoke("get_timer_seconds");

      if (orgSwitchSeqRef.current === switchSeq) {
        setSecondsElapsed(syncedSeconds);
        // Silently fetch remote stats to correct any local/client drift
        invoke<number>("get_org_seconds", { orgId: orgId, memberId })
          .then((remoteSeconds) => {
            if (orgSwitchSeqRef.current === switchSeq) {
              setSecondsElapsed(remoteSeconds);
            }
          })
          .catch(() => { });
      }
    } catch (err: any) {
      console.error("Org switch failed:", err);
      await invoke("write_log", { message: `Org switch error: ${String(err)}` });
    }
  };


  const handleProjectChange = (id: number) => {
    if (isTracking) return;
    setSelectedProjectId(id);
    fetchTasks(id);

    // Add to recent projects
    const project = projects.find(p => p.id === id);
    const org = organizations.find(o => o.id === selectedOrgId);
    if (project && org) {
      setRecentProjects(prev => {
        const newItem = { id, name: project.name, org_id: org.id, org_name: org.name };
        const filtered = prev.filter(p => p.id !== id);
        return [newItem, ...filtered].slice(0, 3);
      });
      // Save last selected
      invoke("set_last_selected", {
        orgId: selectedOrgId,
        orgName: org.name,
        projectId: id,
        projectName: project.name,
      }).catch(err => console.error("Failed to save selected project:", err));
    }
  };

  const handleToggleTracking = async () => {
    if (!isTracking) {
      if (!selectedOrgId || !selectedProjectId) {
        const msg = "Please select an Organization and Project first.";
        try {
          await message(msg, { title: "Validation Error", kind: "warning" });
        } catch (e) {
          window.alert(msg);
        }
        return;
      }
    }
    const newState = !isTracking;
    setIsTracking(newState);
    await invoke("toggle_tracking", { enable: newState });
    await invoke("write_log", { message: newState ? "Tracking Started" : "Tracking Paused" });
  };

  const formatTime = (seconds: number) => {
    const h = Math.floor(seconds / 3600).toString().padStart(2, "0");
    const m = Math.floor((seconds % 3600) / 60).toString().padStart(2, "0");
    const s = (seconds % 60).toString().padStart(2, "0");
    return `${h}:${m}:${s}`;
  };

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    if (isLoggingIn) return;

    setIsLoggingIn(true);
    setError("");
    try {
      const result: any = await invoke("login", { email, password });
      await invoke("write_log", { message: `User logged in: ${email}` });

      // Load organizations
      const orgs: any[] = await invoke("get_organizations");
      setOrganizations(orgs);

      // Extract user display name
      const user = result.user;
      const metadata = user?.user_metadata || {};
      setUserNickname(metadata.full_name || metadata.display_name || email.split('@')[0]);
      setProjects([]);
      setTasks([]);
      setSelectedOrgId(null);
      setSelectedProjectId(null);
      setSelectedTaskId(null);
      setSecondsElapsed(0);
      setIsAuthenticated(true);
    } catch (err: any) {
      resetSessionState();
      setError("Login failed. Please check your credentials.");
      try { await invoke("logout"); } catch (_) { }
      await invoke("write_log", { message: `Login failure: ${String(err)}` });
    } finally {
      setIsLoggingIn(false);
    }
  };

  const handleLogout = async () => {
    try {
      await invoke("logout");
      setIsAuthenticated(false);
      setSecondsElapsed(0);
      setIsTracking(false);
    } catch (err) {
      console.error("Logout failed:", err);
    }
  };

  const handleQuit = async () => {
    await invoke("quit_app");
  };

  useEffect(() => {
    if (showPreferences) {
      invoke("get_launch_on_startup")
        .then((val: any) => setLaunchOnStartup(val))
        .catch(err => console.error(err));
      invoke("get_start_minimized")
        .then((val: any) => setStartMinimized(val))
        .catch(err => console.error(err));
      invoke("get_minimize_to_tray")
        .then((val: any) => setMinToTray(val))
        .catch(err => console.error(err));
    }
  }, [showPreferences]);

  const handleLaunchOnStartupToggle = async (val: boolean) => {
    setLaunchOnStartup(val);
    await invoke("set_launch_on_startup", { enable: val });
  };

  const handleStartMinimizedToggle = async (val: boolean) => {
    setStartMinimized(val);
    await invoke("set_start_minimized", { enable: val });
  };

  const handleIdleAction = async (result: "keep" | "discard" | "stop") => {
    setShowIdleModal(false);
    await invoke("handle_idle_result", { result });
    if (result === "discard" || result === "stop") {
      setIsTracking(false);
    }
    // If discard, we might want to refresh the timer
    const newSeconds: number = await invoke("get_timer_seconds");
    setSecondsElapsed(newSeconds);
  };

  if (!isAuthenticated) {
    return (
      <div className="login-container" style={{ display: 'flex', height: '100vh', alignItems: 'center', justifyContent: 'center', background: '#f8f9fa' }}>
        <div className="login-card" style={{ background: 'white', padding: '40px', borderRadius: '8px', boxShadow: '0 4px 12px rgba(0,0,0,0.1)', width: '400px' }}>
          <h1 style={{ marginBottom: '20px', textAlign: 'center' }}>Absensi Tracker</h1>
          <form onSubmit={handleLogin}>
            <div style={{ marginBottom: '15px' }}>
              <label style={{ display: 'block', fontSize: '12px', color: '#666' }}>Email</label>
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
              <label style={{ display: 'block', fontSize: '12px', color: '#666' }}>Password</label>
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
              {isLoggingIn ? "Logging in..." : "Login"}
            </button>
          </form>
        </div>
      </div>
    );
  }


  return (
    <div className="app-container">
      <Sidebar
        organizations={organizations}
        projects={projects}
        selectedOrgId={selectedOrgId}
        selectedProjectId={selectedProjectId}
        onOrgChange={handleOrgChange}
        onProjectChange={handleProjectChange}
        timerDisplay={formatTime(secondsElapsed)}
        isTracking={isTracking}
        onToggleTracking={handleToggleTracking}
        onRefresh={() => {
          fetchOrganizations();
          if (selectedOrgId) fetchProjects(selectedOrgId);
          if (selectedProjectId) fetchTasks(selectedProjectId);
        }}
        width={sidebarWidth}
      />
      <div
        className="sidebar-resizer"
        onMouseDown={() => setIsResizingSidebar(true)}
      />
      <main className="main-content">
        <TaskList
          tasks={tasks}
          selectedTaskId={selectedTaskId}
          onTaskSelect={setSelectedTaskId}
          projectName={projects.find(p => p.id === selectedProjectId)?.name || ""}
          isTracking={isTracking}
          onToggleTracking={handleToggleTracking}
          userEmail={email}
          onLogout={handleLogout}
          onQuit={handleQuit}
          onPreferences={() => setShowPreferences(true)}
          selectedProjectId={selectedProjectId}
          onTasksChange={setTasks}
          userNickname={userNickname}
          recentProjects={recentProjects}
          onProjectNavigate={(orgId, projId) => {
            handleOrgChange(orgId, projId);
          }}
        />
      </main>

      {showIdleModal && (
        <div className="modal-overlay" style={{
          position: 'fixed', top: 0, left: 0, right: 0, bottom: 0,
          background: 'rgba(0,0,0,0.5)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1000
        }}>
          <div className="modal-content" style={{
            background: 'white', padding: '30px', borderRadius: '8px', width: '400px', textAlign: 'center'
          }}>
            <h2 style={{ color: '#333', marginBottom: '10px' }}>Idle time alert</h2>
            <p style={{ color: '#666', marginBottom: '20px' }}>
              YOU HAVE BEEN IDLE FOR<br />
              <span style={{ fontSize: '24px', fontWeight: 'bold', color: '#007bff' }}>{idleMins} minutes</span>
            </p>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
              <button onClick={() => handleIdleAction("keep")} style={{ padding: '12px', background: '#28a745', color: 'white', border: 'none', borderRadius: '4px', cursor: 'pointer' }}>
                Yes, keep idle time
              </button>
              <button onClick={() => handleIdleAction("discard")} style={{ padding: '12px', background: '#dc3545', color: 'white', border: 'none', borderRadius: '4px', cursor: 'pointer' }}>
                No, discard idle time & Stop
              </button>
              <button onClick={() => handleIdleAction("stop")} style={{ padding: '12px', background: '#6c757d', color: 'white', border: 'none', borderRadius: '4px', cursor: 'pointer' }}>
                Just stop timer
              </button>
            </div>
          </div>
        </div>
      )}
      {showPreferences && (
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
                onClick={() => setShowPreferences(false)}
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
                      This tracker automatically logs active applications (window title), keyboard & mouse counter levels, and visited URLs.
                    </p>
                    <p style={{ fontSize: '13px', color: '#666', lineHeight: 1.5, margin: 0 }}>
                      Screenshots are periodically captured and securely cached on the local drive before uploading.
                    </p>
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
                        No auto start/stop rules have been defined.
                      </p>
                    </div>
                  </div>
                )}

                {activePrefTab === "network" && (
                  <div>
                    <h3 style={{ fontSize: '15px', color: '#333', margin: '0 0 10px 0', fontWeight: 'bold' }}>Network & Proxy</h3>
                    <p style={{ fontSize: '13px', color: '#666', lineHeight: 1.5, margin: 0 }}>
                      The client connects directly to endpoints. Proxy auto-configuring is enabled by default.
                    </p>
                  </div>
                )}

                {activePrefTab === "about" && (
                  <div style={{ textAlign: 'center', padding: '10px 0' }}>
                    <h3 style={{ fontSize: '18px', color: '#333', margin: '0 0 5px 0', fontWeight: 'bold' }}>Absensi Tracker</h3>
                    <p style={{ fontSize: '13px', color: '#888', margin: '0 0 15px 0' }}>v0.1.0 (Tauri 2 Distribution)</p>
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
                  onClick={() => setShowPreferences(false)}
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
      )}

      {showWaylandModal && (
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
                setShowWaylandModal(false);
              }}
              style={{ width: '100%', padding: '12px', background: '#007bff', color: 'white', border: 'none', borderRadius: '6px', cursor: 'pointer', fontWeight: 'bold' }}
            >
              OK, Saya Mengerti & Lanjutkan
            </button>
          </div>
        </div>
      )}

      {!isOnline && (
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
      )}
    </div>
  );
}

export default App;
