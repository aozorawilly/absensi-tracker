export interface Organization {
  id: number;
  name: string;
  member_id?: number | null;
}

export interface Project {
  id: number;
  name: string;
  organization_id: number;
  total_seconds?: number;
  org_id?: number;
  org_name?: string;
}

export interface TaskModel {
  id: number;
  name: string;
  project_id: number;
  status_id: number;
  user_id?: string | null;
  created_at?: string | null;
}

export interface SessionData {
  authenticated: boolean;
  user?: {
    email: string;
    user_metadata?: {
      nickname?: string;
      full_name?: string;
      display_name?: string;
      [key: string]: any;
    };
  };
}

export interface LastSelected {
  orgId: number;
  orgName: string;
  projectId: number;
  projectName: string;
}
