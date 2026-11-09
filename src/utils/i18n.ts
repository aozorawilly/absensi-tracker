export const translations = {
  id: {
    login: {
      email: "Email",
      password: "Kata Sandi",
      button: "Masuk",
      checking: "Memeriksa...",
      invalidEmail: "Format email tidak valid",
      emptyPassword: "Kata sandi tidak boleh kosong",
      failed: "Gagal Masuk"
    },
    sidebar: {
      totalTracked: "TOTAL WAKTU TEREKAM HARI INI",
      organization: "ORGANISASI",
      project: "PROYEK",
      searchProject: "Cari proyek...",
      noOrg: "Tidak ada organisasi.",
      noProject: "Belum ada proyek yang ditugaskan.",
      refresh: "Muat Ulang"
    },
    tasks: {
      header: "Tugas",
      noProjectSelected: "Pilih proyek untuk melihat tugas",
      searchTasks: "Cari tugas...",
      startWorking: "Mulai Bekerja",
      stopWorking: "Berhenti Bekerja",
      recentProjects: "Proyek Terakhir",
      noRecentProjects: "Tidak ada proyek terakhir",
      signedInAs: "Masuk sebagai",
      signOut: "Keluar Akun",
      preferences: "Pengaturan...",
      checkUpdates: "Cek Update",
      quit: "Tutup Aplikasi",
      createTask: "Buat Tugas Baru",
      task: "Tugas",
      createdAt: "Dibuat pada",
      noTaskMatch: "Tugas tidak ditemukan.",
      noTaskAssigned: "Belum ada tugas untuk proyek ini.",
      addTaskTo: "Tambah Tugas ke",
      taskName: "Nama Tugas",
      cancel: "Batal",
      done: "Selesai",
      validationTitle: "Validasi",
      validationMsg: "Silakan pilih proyek di sidebar terlebih dahulu.",
      createTaskFailed: "Pembuatan Tugas Gagal",
      failedToCreate: "Gagal membuat tugas:",
      confirmDelete: "Konfirmasi Hapus",
      deleteTaskPrompt: "Hapus tugas '{taskName}'? Tindakan ini tidak dapat dibatalkan.",
      updateAvailable: "Update Aplikasi Tersedia",
      updateAvailableMsg: "Update {version} telah tersedia.\n\nCatatan Rilis:\n{body}\n\nUnduh dan install sekarang?",
      yesInstall: "Ya, Install Sekarang",
      later: "Nanti",
      noUpdate: "Tidak Ada Update",
      latestVersion: "Anda sudah menggunakan versi terbaru."
    }
  },
  en: {
    login: {
      email: "Email",
      password: "Password",
      button: "Login",
      checking: "Checking...",
      invalidEmail: "Invalid email format",
      emptyPassword: "Password cannot be empty",
      failed: "Login Failed"
    },
    sidebar: {
      totalTracked: "TOTAL TRACKED TODAY",
      organization: "ORGANIZATION",
      project: "PROJECT",
      searchProject: "Search project...",
      noOrg: "No organizations found.",
      noProject: "No projects assigned to you yet.",
      refresh: "Refresh"
    },
    tasks: {
      header: "Tasks",
      noProjectSelected: "Select a project to see tasks",
      searchTasks: "Search tasks...",
      startWorking: "Start Working",
      stopWorking: "Stop Working",
      recentProjects: "Recent Projects",
      noRecentProjects: "No recent projects",
      signedInAs: "Signed in as",
      signOut: "Sign Out",
      preferences: "Preferences...",
      checkUpdates: "Check for Updates",
      quit: "Quit App",
      createTask: "Create a Task",
      task: "Task",
      createdAt: "Created",
      noTaskMatch: "No tasks match your search.",
      noTaskAssigned: "No tasks found for this project.",
      addTaskTo: "Add Task to project",
      taskName: "Task Name",
      cancel: "Cancel",
      done: "Done",
      validationTitle: "Validation",
      validationMsg: "Please select a project from the sidebar first.",
      createTaskFailed: "Create Task Failed",
      failedToCreate: "Failed to create task:",
      confirmDelete: "Confirm Delete",
      deleteTaskPrompt: "Delete task '{taskName}'? This action cannot be undone.",
      updateAvailable: "App Update Available",
      updateAvailableMsg: "Update {version} is available.\n\nRelease notes:\n{body}\n\nDownload and install now?",
      yesInstall: "Yes, Install Now",
      later: "Later",
      noUpdate: "No Update Found",
      latestVersion: "You are on the latest version."
    }
  }
};

export type Language = 'id' | 'en';

export const t = (lang: Language = 'en', section: 'login' | 'sidebar' | 'tasks', key: string): string => {
  const dictionary = translations[lang] || translations['en'];
  const sec = dictionary[section] as Record<string, string>;
  return sec ? (sec[key] || key) : key;
};
