import { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Sidebar } from "./components/Sidebar";
import { TaskList } from "./components/TaskList";
import { listen } from "@tauri-apps/api/event";
import { message, ask } from "@tauri-apps/plugin-dialog";
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { log } from "./utils/log";
import { fetchWithRetry } from "./utils/fetchWithRetry";
import { Login } from "./components/Login";
import { PreferencesModal } from "./components/Modals/PreferencesModal";
import { IdleModal } from "./components/Modals/IdleModal";
import { WaylandModal } from "./components/Modals/WaylandModal";
// import { ExtensionOnboardingModal } from "./components/Modals/ExtensionOnboardingModal";
import { OfflineIndicator } from "./components/OfflineIndicator";
import { useAppStore } from "./store/useAppStore";
import { Organization, Project, TaskModel, SessionData, LastSelected } from "./types";

function App() {
  const [isAuthenticated, setIsAuthenticated] = useState(false);

  // Zustand State
    const {
    organizations, setOrganizations,
    projects, setProjects,
    tasks, setTasks,
    selectedOrgId, setSelectedOrgId,
    selectedProjectId, setSelectedProjectId,
    selectedTaskId, setSelectedTaskId,
    setUserNickname,
    setEmail,
    setRecentProjects,
    secondsElapsed, setSecondsElapsed,
    isTracking, setIsTracking
  } = useAppStore();

  // Local UI State
  const [showIdleModal, setShowIdleModal] = useState(false);
  const [showPreferences, setShowPreferences] = useState(false);
  const [idleMins, setIdleMins] = useState(0);
  const [sidebarWidth, setSidebarWidth] = useState(280);
  const [isResizingSidebar, setIsResizingSidebar] = useState(false);
  const [showWaylandModal, setShowWaylandModal] = useState<boolean>(false);
  // const [showExtensionOnboarding, setShowExtensionOnboarding] = useState<boolean>(false);
  // Update checker: simpan info update yang tertunda saat tracking sedang aktif
  const [pendingUpdate, setPendingUpdate] = useState<{ version: string; body?: string | null; install: () => Promise<void> } | null>(null);
  
      
  const timerRef = useRef<number | null>(null);
  const orgSwitchSeqRef = useRef(0);

  useEffect(() => {
    let isChecking = false;

    const checkForUpdates = async () => {
      if (isChecking) return;
      isChecking = true;

      try {
        const update = await check();
        if (update) {
          log(`[Updater] Found update: ${update.version}`);

          // Snooze: jika user sudah pilih "Besok", skip sampai besok
          const snoozeUntil = localStorage.getItem("update_snooze_until");
          if (snoozeUntil && new Date().toISOString() < snoozeUntil) {
            log(`[Updater] Update snoozed until ${snoozeUntil}, skipping prompt`);
            return;
          }

          // Defer: jika sedang tracking, simpan update info dan tampilkan setelah tracking berhenti
          const currentIsTracking = useAppStore.getState().isTracking;
          if (currentIsTracking) {
            log(`[Updater] Tracking aktif, defer update notification untuk ${update.version}`);
            setPendingUpdate({
              version: update.version,
              body: update.body,
              install: async () => {
                await update.downloadAndInstall();
                await relaunch();
              }
            });
            return;
          }

          await promptUpdate(update.version, update.body ?? null, async () => {
            await update.downloadAndInstall();
            await relaunch();
          });
        }
      } catch (err) {
        log(`[Updater] Failed to check for updates: ${err}`);
      } finally {
        isChecking = false;
      }
    };
    checkForUpdates();

    const UPDATE_CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000;
    const intervalId = window.setInterval(checkForUpdates, UPDATE_CHECK_INTERVAL_MS);

    return () => window.clearInterval(intervalId);
  }, []);

  // Helper: show update dialog with a "Remind Me Tomorrow" snooze option
  const promptUpdate = async (
    version: string,
    body: string | null,
    install: () => Promise<void>
  ) => {
    const promptMsg =
      `Versi baru (${version}) telah tersedia!\n\nCatatan Rilis:\n${body || 'Minor update'}\n\n` +
      `Unduh dan install sekarang, atau ingatkan kembali besok?`;
    try {
      const yes = await ask(promptMsg, {
        title: 'Update Tersedia',
        kind: 'info',
        okLabel: 'Ya, Install Sekarang',
        cancelLabel: 'Ingatkan Besok',
      });
      if (yes) {
        await install();
      } else {
        // Snooze for 24 hours
        const tomorrow = new Date();
        tomorrow.setDate(tomorrow.getDate() + 1);
        localStorage.setItem("update_snooze_until", tomorrow.toISOString());
        log(`[Updater] Update snoozed until ${tomorrow.toISOString()}`);
      }
    } catch (err) {
      log(`[Updater] Failed to show update prompt: ${err}`);
    }
  };

  useEffect(() => {
    // 1. Sidebar resizing logic
    if (isResizingSidebar) {
      const handleMouseMove = (e: MouseEvent) => {
        setSidebarWidth(Math.max(200, Math.min(480, e.clientX)));
      };
      const handleMouseUp = () => setIsResizingSidebar(false);
      document.addEventListener("mousemove", handleMouseMove);
      document.addEventListener("mouseup", handleMouseUp);
      return () => {
        document.removeEventListener("mousemove", handleMouseMove);
        document.removeEventListener("mouseup", handleMouseUp);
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
        const session: SessionData = await invoke("get_session");
        if (session && session.authenticated) {
          const metadata = session.user?.user_metadata || {};
          const userEmail = session.user?.email || "";
          const nickname = metadata.nickname || metadata.full_name || metadata.display_name || userEmail.split('@')[0];
          const lang = metadata.language || metadata.locale || 'en';
          useAppStore.getState().setLanguage(lang.startsWith('id') ? 'id' : 'en');
          setIsAuthenticated(true);
          setEmail(userEmail);
          setUserNickname(nickname);
          log(`[Startup] Session restored: ${userEmail} (nickname: ${nickname}, lang: ${lang})`);
          setIsAuthenticated(true);
          log("[Startup] isAuthenticated → true");
        } else {
          log("[Startup] No valid session found, clearing state.");
          setIsAuthenticated(false);
          useAppStore.getState().resetData();
          try { await invoke("logout"); } catch (_) {}
        }
      } catch (err) {
        log(`[Startup] checkSession FAILED: ${err}`);
        setIsAuthenticated(false);
        useAppStore.getState().resetData();
        try { await invoke("logout"); } catch (_) {}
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

  
  useEffect(() => {
    if (isAuthenticated) {
      invoke("set_active_ids", {
        projectId: selectedProjectId || 0,
        taskId: selectedTaskId || 0
      }).catch(err => console.error("Failed to sync active IDs:", err));
    }
  }, [selectedProjectId, selectedTaskId, isAuthenticated]);

  // Cek extension status saat pertama login — tampilkan onboarding jika belum paired
  /* 
  useEffect(() => {
    if (!isAuthenticated) return;
    const never = localStorage.getItem("never_show_extension_onboarding") === "true";
    if (never) return;
    const checkExt = async () => {
      try {
        const s = await invoke<{ paired: boolean }>("check_extension_status");
        if (!s.paired) {
          setShowExtensionOnboarding(true);
        }
      } catch {
        // Gagal invoke — jangan tampilkan modal (jangan ganggu user)
      }
    };
    void checkExt();
  }, [isAuthenticated]);
  */

  useEffect(() => {
    if (isAuthenticated) {
      log("[Startup] isAuthenticated=true, triggering fetchOrganizations");
      fetchOrganizations();

      // Restore status tracking dari backend (sumber kebenaran yang sebenarnya) —
      // penting karena backend Rust TIDAK restart saat webview di-refresh,
      // jadi status is_tracking di sana bisa saja masih true walau
      // Zustand store di frontend baru saja reset ke default (false).
      invoke<boolean>("get_is_tracking")
        .then((backendIsTracking) => {
          log(`[Startup] Restoring isTracking from backend: ${backendIsTracking}`);
          setIsTracking(backendIsTracking);
        })
        .catch((err) => console.error("[Startup] Failed to restore tracking status:", err));
    }
  }, [isAuthenticated]);

  useEffect(() => {
    // Refresh data saat koneksi pulih (OfflineIndicator mengelola tampilan status secara mandiri)
    const handleOnline = () => {
      if (isAuthenticated) {
        fetchOrganizations();
      }
    };
    window.addEventListener("online", handleOnline);
    return () => {
      window.removeEventListener("online", handleOnline);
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
    // A2: Reset tampilan timer ke 0 saat backend mendeteksi pergantian hari
    const unlistenMidnightReset = listen("midnight-reset", () => {
      log("[Timer] Midnight reset event received, resetting displayed timer to 0");
      setSecondsElapsed(0);
    });
    return () => {
      unlistenPrompt.then(f => f());
      unlistenUpdate.then(f => f());
      unlistenMidnightReset.then(f => f()); // A2
    };
  }, []);

  // A4: Refresh nilai timer saat jendela difokuskan kembali (misal dari system tray)
  // Mencegah tampilan timer yang basi saat dibuka kembali keesokan harinya
  useEffect(() => {
    const appWindow = getCurrentWindow();
    const unlistenFocus = appWindow.onFocusChanged(({ payload: focused }) => {
      if (focused && isAuthenticated) {
        log("[Focus] Window focused, refreshing realtime timer value");
        invoke<number>("get_realtime_seconds")
          .then((secs) => setSecondsElapsed(secs))
          .catch((err) => console.error("[Focus] Failed to refresh timer on focus:", err));
      }
    });
    return () => {
      unlistenFocus.then(f => f());
    };
  }, [isAuthenticated]);

  useEffect(() => {
    if (isTracking) {
      timerRef.current = window.setInterval(() => {
        invoke<number>("get_realtime_seconds").then((realSeconds) => {
          const state = useAppStore.getState();
          const prevSeconds = state.secondsElapsed;
          
          if (realSeconds !== prevSeconds) {
            setSecondsElapsed(realSeconds);
            
            // Increment project seconds locally based on the delta to avoid full refetch
            if (state.selectedProjectId) {
              const delta = realSeconds - prevSeconds;
              if (delta > 0 && delta < 60) {
                setProjects(state.projects.map((p: Project) =>
                  p.id === state.selectedProjectId ? { ...p, total_seconds: Math.max(0, (p.total_seconds || 0) + delta) } : p
                ));
              }
            }
          }
        }).catch(err => console.error("Failed to fetch realtime timer:", err));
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
      const cachedOrgs: Organization[] = await invoke("get_cached_organizations");
      if (cachedOrgs && cachedOrgs.length > 0) {
        setOrganizations(cachedOrgs);
        log(`[Startup] Loaded ${cachedOrgs.length} cached organizations. Displaying immediately.`);

        const lastSelected: LastSelected = await invoke("get_last_selected");
        if (lastSelected && lastSelected.orgId && lastSelected.projectId) {
          const orgExists = cachedOrgs.some(o => o.id === lastSelected.orgId);
          if (orgExists) {
            handleOrgChange(lastSelected.orgId, lastSelected.projectId, cachedOrgs, true);
          }
        }
      }
    } catch (e) {
      log(`[Startup] Failed to load cached organizations: ${e}`);
    }

    log("[Startup] Fetching fresh orgs from server...");
    try {
      const data = await fetchWithRetry<Organization[]>(() => invoke("get_organizations"), {
        label: "get_organizations", maxRetries: MAX_RETRIES
      });
      log(`[Startup] get_organizations SUCCESS: received ${data.length} orgs`);
      setOrganizations(data);

      const lastSelected: LastSelected = await invoke("get_last_selected");
      if (lastSelected && lastSelected.orgId && lastSelected.projectId) {
        const orgExists = data.some(o => o.id === lastSelected.orgId);
        if (orgExists) {
          log(`[Startup] Restoring last selected org=${lastSelected.orgId} project=${lastSelected.projectId}`);
          handleOrgChange(lastSelected.orgId, lastSelected.projectId, data, true);
        } else {
          log(`[Startup] Last selected org ${lastSelected.orgId} not found in fetched data`);
        }
      } else if (data.length > 0) {
        log(`[Startup] No last selected org/project, auto-selecting first org=${data[0].id}`);
        handleOrgChange(data[0].id, undefined, data, true);
      } else {
        log(`[Startup] No last selected org/project and no organizations found`);
      }
    } catch (err) {
      log("[Startup] All retries exhausted.");
      // Only use fallback if organizations state is completely empty
      if (organizations.length === 0) {
        log("[Startup] Organizations empty, attempting lastSelected fallback...");
        try {
          const lastSelected: LastSelected = await invoke("get_last_selected");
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
                organization_id: lastSelected.orgId,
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
        const cachedProjects: Project[] = await invoke("get_cached_projects", { orgId });
        if (cachedProjects && cachedProjects.length > 0) {
          const initialCached = cachedProjects.map((p) => {
            const existing = useAppStore.getState().projects.find(sp => sp.id === p.id);
            return { ...p, total_seconds: existing?.total_seconds || 0 };
          });
          if (switchSeq === undefined || orgSwitchSeqRef.current === switchSeq) {
            setProjects(initialCached);
            log(`[Startup] Loaded ${cachedProjects.length} cached projects for org ${orgId}.`);
          }
        }
      } catch (e) {
        log(`[Startup] Failed to load cached projects: ${e}`);
      }
      // -------------------------

      const currentOrgs = useAppStore.getState().organizations;
      const org = currentOrgs.find((o) => o.id === orgId);
      if (!org) return [];
      const memberId = org.member_id ?? null;

      const MAX_RETRIES = 3;
      let data: Project[] = [];
      for (let attempt = 1; attempt <= MAX_RETRIES; attempt++) {
        try {
          data = await invoke<Project[]>("get_projects", { orgId, memberId });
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

      // Show projects immediately, preserving total_seconds to avoid flashing to 0
      const initialProjects = data.map((p) => {
        const existing = useAppStore.getState().projects.find(sp => sp.id === p.id);
        return { ...p, total_seconds: existing?.total_seconds || 0 };
      });
      if (switchSeq !== undefined && orgSwitchSeqRef.current !== switchSeq) return [];
      setProjects(initialProjects);
      // Then update per-project stats in background without blocking UI
      data.forEach(async (p) => {
        try {
          const total_seconds: number = await invoke("get_project_seconds", { projectId: p.id, memberId });
          if (switchSeq !== undefined && orgSwitchSeqRef.current !== switchSeq) return;
          const state = useAppStore.getState();
          const existing = state.projects.find(sp => sp.id === p.id);
          
          // Ignore 0 if we already have a valid time (prevents rate-limit/network failures from resetting to 0)
          if (total_seconds === 0 && (existing?.total_seconds || 0) > 0) return;
          
          if (total_seconds !== existing?.total_seconds) {
            setProjects(state.projects.map((proj: Project) => proj.id === p.id ? { ...proj, total_seconds } : proj));
          }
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
      const data: TaskModel[] = await invoke("get_tasks", { projectId });
      if (switchSeq !== undefined && orgSwitchSeqRef.current !== switchSeq) return;
      setTasks(data);
    } catch (err) {
      console.error("Failed to fetch tasks:", err);
    }
  };
  const handleOrgChange = async (orgId: number, targetProjectId?: number, orgsList?: Organization[], isRestoring: boolean = false) => {
    const storeState = useAppStore.getState();
    if (storeState.isTracking && !isRestoring) return;

    const isSameOrg = storeState.selectedOrgId === orgId;
    // Skip resetting UI state if restoring/reconnecting to the already-active org while tracking
    if (isRestoring && isSameOrg && storeState.isTracking) {
      return;
    }

    const switchSeq = orgSwitchSeqRef.current + 1;
    orgSwitchSeqRef.current = switchSeq;

    // 1. Instant UI update — preserve displayed timer & projects when refreshing the same org
    setSelectedOrgId(orgId);
    if (!isSameOrg) {
      setSelectedProjectId(null);
      setSelectedTaskId(null);
      setProjects([]);
      setTasks([]);
      setSecondsElapsed(0);
    }

    try {
      await invoke("write_log", { message: `Switching to org ${orgId} (Instant Mode)...` });
      const currentOrgs = orgsList || useAppStore.getState().organizations;
      const selectedOrg = currentOrgs.find((org) => org.id === orgId);
      const memberId = selectedOrg?.member_id ?? null;

      // START background switch - do NOT await here to keep UI snappy
      const switchPromise = invoke("set_active_org", {
        orgId: orgId,
        currentSeconds: useAppStore.getState().secondsElapsed,
        memberId: memberId
      });

      // Fetch projects in parallel
      const loadedProjectsPromise = fetchProjects(orgId, switchSeq);

      const loadedProjects = await loadedProjectsPromise;
      if (orgSwitchSeqRef.current !== switchSeq) return;

      if (loadedProjects.length > 0) {
        const currentProjId = useAppStore.getState().selectedProjectId;
        const preferredProjId = targetProjectId ?? (isSameOrg ? currentProjId ?? undefined : undefined);
        const isProjectValid = preferredProjId && loadedProjects.some(p => p.id === preferredProjId);
        const nextProjectId = isProjectValid ? preferredProjId! : loadedProjects[0].id;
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
      const syncedSeconds: number = await invoke("get_realtime_seconds");

      if (orgSwitchSeqRef.current === switchSeq) {
        setSecondsElapsed(syncedSeconds);
        // Silently fetch remote stats when idle to correct any local/client drift
        invoke<number>("get_org_seconds", { orgId: orgId, memberId })
          .then((remoteSeconds) => {
            const latest = useAppStore.getState();
            if (orgSwitchSeqRef.current === switchSeq && !latest.isTracking) {
              setSecondsElapsed(Math.max(remoteSeconds, syncedSeconds));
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

    if (newState) {
      const project = projects.find(p => p.id === selectedProjectId);
      const org = organizations.find(o => o.id === selectedOrgId);
      if (project && org) {
        const rp = { id: project.id, name: project.name, organization_id: org.id, org_name: org.name };
        setRecentProjects([rp]);
        localStorage.setItem("recent_project", JSON.stringify(rp));
      }
    }

    // Tampilkan pending update saat tracking berhenti
    if (!newState && pendingUpdate) {
      const pu = pendingUpdate;
      setPendingUpdate(null);
      setTimeout(() => {
        promptUpdate(pu.version, pu.body ?? null, pu.install)
          .catch(err => log(`[Updater] Failed to show pending update: ${err}`));
      }, 1000); // Beri jeda singkat agar UI tracking berhenti dulu
    }

    // Linux preflight: warn if features may not work as expected (native dialog only)
    if (newState && navigator.userAgent.toLowerCase().includes("linux")) {
      const today = new Date().toISOString().split("T")[0];
      const lastShown = localStorage.getItem("linux_preflight_date");
      if (lastShown !== today) {
        const reasons: string[] = [];
        try {
          const diagStr: string = await invoke("get_diagnostics");
          const caps = JSON.parse(diagStr);
          if (caps.session === "wayland") reasons.push("Wayland session detected");
          if (!caps.evdev_permission) reasons.push("Keyboard/mouse activity tracking may be limited");
          if (!caps.screenshot_supported) reasons.push("Screenshot capture may not work");
          if (!caps.atspi_bus_available || !caps.atspi_enabled) reasons.push("Browser URL tracking may be limited");
          if (caps.desktop === "gnome" && caps.session === "wayland") reasons.push("Active window detection may be limited");
        } catch {
          reasons.push("Linux capability detection failed");
        }
        if (reasons.length > 0) {
          localStorage.setItem("linux_preflight_date", today);
          const proceed = await ask(
            `Some Linux features may not work as expected:\\n- ${reasons.join("\\n- ")}\\n\\nContinue tracking?`,
            { title: "Linux Compatibility Notice", kind: "warning", okLabel: "Continue", cancelLabel: "Cancel" }
          );
          if (!proceed) {
            setIsTracking(false);
            return;
          }
        }
      }
    }

    try {
      await invoke("toggle_tracking", { enable: newState });
      await invoke("write_log", { message: newState ? "Tracking Started" : "Tracking Paused" });
    } catch (err) {
      setIsTracking(!newState);
      console.error("Failed to toggle tracking:", err);
      await invoke("write_log", { message: `toggle_tracking failed: ${String(err)}` }).catch(() => {});
      return;
    }

    // ── Linux URL tracking notice (once per day) ────────────────────────────
    // Browser URL tracking is not natively available on Linux without a
    // companion browser extension. We notify the user on the first timer
    // start of each day so they are aware, without being intrusive.
    if (newState && navigator.userAgent.toLowerCase().includes("linux")) {
      const today = new Date().toISOString().split("T")[0];
      const lastShown = localStorage.getItem("linux_url_notice_date");
      if (lastShown !== today) {
        localStorage.setItem("linux_url_notice_date", today);
        try {
          await message(
            "Browser URL tracking on Linux requires a companion browser extension.\n" +
            "Time tracking, screenshots, and app activity are working normally.",
            { title: "Linux System Notice", kind: "info" }
          );
        } catch {
          // Dialog plugin not available — silently skip
        }
      }
    }
  };

  const formatTime = (seconds: number) => {
    const h = Math.floor(seconds / 3600).toString().padStart(2, "0");
    const m = Math.floor((seconds % 3600) / 60).toString().padStart(2, "0");
    const s = (seconds % 60).toString().padStart(2, "0");
    return `${h}:${m}:${s}`;
  };

  const handleLoginSuccess = (loginEmail: string, nickname: string, orgs: Organization[]) => {
    setEmail(loginEmail);
    setUserNickname(nickname);
    setOrganizations(orgs);
    setProjects([]);
    setTasks([]);
    setSelectedOrgId(null);
    setSelectedProjectId(null);
    setSelectedTaskId(null);
    setSecondsElapsed(0);
    setIsAuthenticated(true);
  };

  const handleLogout = async () => {
    try {
      await invoke("logout");
      localStorage.removeItem("recent_project");
      useAppStore.getState().resetData();
      setIsAuthenticated(false);
    } catch (err) {
      console.error("Logout failed:", err);
    }
  };

  const handleQuit = async () => {
    await invoke("quit_app");
  };



  
  
  const handleIdleAction = async (result: "keep" | "discard" | "discard_resume" | "stop") => {
    setShowIdleModal(false);
    const oldSeconds = useAppStore.getState().secondsElapsed;
    await invoke("handle_idle_result", { result });
    if (result === "discard" || result === "stop") {
      await invoke("toggle_tracking", { enable: false });
      setIsTracking(false);
    }
    const newSeconds: number = await invoke("get_realtime_seconds");
    setSecondsElapsed(newSeconds);

    // Propagate idle delta to the active project's total_seconds
    const delta = newSeconds - oldSeconds;
    if (delta > 0 && useAppStore.getState().selectedProjectId) {
      const state = useAppStore.getState();
      setProjects(state.projects.map((p: Project) =>
        p.id === state.selectedProjectId
          ? { ...p, total_seconds: Math.max(0, (p.total_seconds || 0) + delta) }
          : p
      ));
    }
  };

  if (!isAuthenticated) {
    return <Login onLoginSuccess={handleLoginSuccess} />;
  }


  return (
    <div className="app-container">
      <Sidebar
        onOrgChange={handleOrgChange}
        onProjectChange={handleProjectChange}
        timerDisplay={formatTime(secondsElapsed)}
        onToggleTracking={handleToggleTracking}
        onRefresh={() => {
          fetchOrganizations();
          if (selectedOrgId) fetchProjects(selectedOrgId);
          if (selectedProjectId) fetchTasks(selectedProjectId);
        }}
        width={sidebarWidth}
        isIdlePaused={showIdleModal}
      />
      <div
        className="sidebar-resizer"
        onMouseDown={() => setIsResizingSidebar(true)}
      />
      <main className="main-content">
        <TaskList
          onTaskSelect={setSelectedTaskId}
          projectName={projects.find(p => p.id === selectedProjectId)?.name || ""}
          onToggleTracking={handleToggleTracking}
          onLogout={handleLogout}
          onQuit={handleQuit}
          onPreferences={() => setShowPreferences(true)}
          onProjectNavigate={(orgId, projId) => {
            if (orgId === selectedOrgId) {
              handleProjectChange(projId);
            } else {
              handleOrgChange(orgId, projId);
            }
          }}
        />
      </main>

      {showIdleModal && (
        <IdleModal
          idleMins={idleMins}
          projectName={projects.find(p => p.id === selectedProjectId)?.name || ""}
          taskName={tasks.find(t => t.id === selectedTaskId)?.name}
          onAction={handleIdleAction}
        />
      )}
      {showPreferences && (
        <PreferencesModal onClose={() => setShowPreferences(false)} />
      )}



      {showWaylandModal && (
        <WaylandModal onClose={() => setShowWaylandModal(false)} />
      )}

      {/*
      {showExtensionOnboarding && (
        <ExtensionOnboardingModal onClose={() => setShowExtensionOnboarding(false)} />
      )}
      */}

      <OfflineIndicator />
    </div>
  );
}

export default App;
