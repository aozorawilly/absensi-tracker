import { create } from 'zustand';
import { Organization, Project, TaskModel } from "../types";

interface AppState {
  // Data State
  organizations: Organization[];
  projects: Project[];
  tasks: TaskModel[];
  
  // Selection State
  selectedOrgId: number | null;
  selectedProjectId: number | null;
  selectedTaskId: number | null;

  // Timer State
  isTracking: boolean;
  secondsElapsed: number;
  idleMins: number;

  // User State
  userNickname: string;
  email: string;
  language: 'id' | 'en';

  // Feature State
  recentProjects: Project[];
  recentTasks: TaskModel[];

  // Actions
  setOrganizations: (orgs: Organization[]) => void;
  setProjects: (projs: Project[]) => void;
  setTasks: (tasks: TaskModel[]) => void;

  setSelectedOrgId: (id: number | null) => void;
  setSelectedProjectId: (id: number | null) => void;
  setSelectedTaskId: (id: number | null) => void;

  setIsTracking: (tracking: boolean) => void;
  setSecondsElapsed: (seconds: number) => void;
  setIdleMins: (mins: number) => void;

  setUserNickname: (nickname: string) => void;
  setEmail: (email: string) => void;
  setLanguage: (lang: 'id' | 'en') => void;
  
  setRecentProjects: (projects: Project[]) => void;
  setRecentTasks: (tasks: TaskModel[]) => void;

  // Convenient reset action
  resetData: () => void;
}

const loadRecentProjects = () => {
  const saved = localStorage.getItem("recent_project");
  try { return saved ? [JSON.parse(saved)] : []; } catch { return []; }
};

export const useAppStore = create<AppState>((set) => ({
  organizations: [],
  projects: [],
  tasks: [],

  selectedOrgId: null,
  selectedProjectId: null,
  selectedTaskId: null,

  isTracking: false,
  secondsElapsed: 0,
  idleMins: 0,

  userNickname: "",
  email: "",
  language: "en",

  recentProjects: loadRecentProjects(),
  recentTasks: [],

  setOrganizations: (orgs) => set({ organizations: orgs }),
  setProjects: (projs) => set({ projects: projs }),
  setTasks: (tasks) => set({ tasks: tasks }),

  setSelectedOrgId: (id) => set({ selectedOrgId: id }),
  setSelectedProjectId: (id) => set({ selectedProjectId: id }),
  setSelectedTaskId: (id) => set({ selectedTaskId: id }),

  setIsTracking: (tracking) => set({ isTracking: tracking }),
  setSecondsElapsed: (seconds) => set({ secondsElapsed: seconds }),
  setIdleMins: (mins) => set({ idleMins: mins }),

  setUserNickname: (nickname) => set({ userNickname: nickname }),
  setEmail: (email) => set({ email: email }),
  setLanguage: (lang) => set({ language: lang }),

  setRecentProjects: (projects) => {
    set({ recentProjects: projects });
    if (projects.length > 0) {
      localStorage.setItem("recent_project", JSON.stringify(projects[0]));
    }
  },
  setRecentTasks: (tasks) => set({ recentTasks: tasks }),

  resetData: () => set({
    organizations: [],
    projects: [],
    tasks: [],
    selectedOrgId: null,
    selectedProjectId: null,
    selectedTaskId: null,
    isTracking: false,
    secondsElapsed: 0,
    userNickname: "",
    email: "",
    language: "en",
    recentProjects: []
  })
}));
