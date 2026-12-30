//! Local desktop views share task streams. Each store still has one owning manager.
use super::*;

pub(super) struct View {
    project: Weak<crate::Project>,
    sink: AgentSink,
    sources: Vec<Weak<AgentManager>>,
}

fn desktop(host: &Host, window: &str) -> bool {
    host.local_desktop
        && (window == "main" || window.strip_prefix("project-").is_some_and(|n| n.parse::<u32>().is_ok()))
        && host.project(window).is_ok_and(|p| !p.light && p.is_trusted())
}

fn known_roots(host: &Host) -> HashSet<PathBuf> {
    let mut roots = ide_workspace::RecentProjects::load(&host.config_dir).paths();
    if let Ok(decisions) = host.trust.decisions() {
        roots.extend(decisions.projects);
    }
    roots.extend(host.projects().into_iter().filter(|p| !p.light && p.is_trusted()).map(|p| p.root.clone()));
    roots.into_iter().filter(|p| p.is_dir()).map(|p| canonical(&p)).collect()
}

impl AutomationService {
    pub(super) fn shared_access(host: &Host, window: &str, root: &Path) -> bool {
        desktop(host, window) && host.trust.window_trusted(root).unwrap_or(false)
    }

    pub(super) fn has_shared_view(manager: &AgentManager) -> bool {
        manager.subscribers().iter().any(|key| key.starts_with("__shared_"))
    }

    pub(super) fn remove_shared_view(&self, key: &str) {
        if let Some(view) = self.shared_views.lock().remove(key) {
            for source in view.sources.into_iter().filter_map(|weak| weak.upgrade()) {
                source.unsubscribe(&format!("__shared_{key}"));
            }
        }
    }

    fn attach_views(&self, host: &Host, root: &Path, manager: &Arc<AgentManager>, requesting: Option<&str>) -> Vec<AgentTask> {
        let mut tasks = Vec::new();
        for (key, view) in self.shared_views.lock().iter_mut() {
            let Some(project) = view.project.upgrade() else { continue };
            if !project.is_trusted() || Arc::ptr_eq(manager, &project.agents)
                || view.sources.iter().any(|s| s.ptr_eq(&Arc::downgrade(manager))) {
                continue;
            }
            let sink = view.sink.clone();
            let recipient = view.project.clone();
            let trust = host.trust.clone();
            let source = root.to_owned();
            let snapshot = manager.subscribe_as(&format!("__shared_{key}"), Arc::new(move |event| {
                if !matches!(event, AgentEvent::TaskOrganization { .. })
                    && recipient.upgrade().is_some_and(|p| p.is_trusted())
                    && trust.trusted(&source).unwrap_or(false)
                {
                    sink(event);
                }
            }));
            view.sources.push(Arc::downgrade(manager));
            if requesting == Some(key.as_str()) {
                tasks = snapshot;
                for task in &mut tasks {
                    task.project_root.get_or_insert_with(|| ide_core::IpcPath(root.to_owned()));
                }
            }
        }
        tasks
    }

    pub(crate) fn subscribe_shared(&self, host: &Host, window: &str, key: &str, sink: AgentSink) -> Vec<AgentTask> {
        self.remove_shared_view(key);
        if !desktop(host, window) {
            return Vec::new();
        }
        let Ok(project) = host.project(window) else { return Vec::new() };
        // Subscribe to chat-only events even before the first independent task exists.
        let _ = self.resolve_chat_agents(host);
        self.shared_views.lock().insert(key.to_owned(), View {
            project: Arc::downgrade(&project), sink, sources: Vec::new(),
        });
        self.attach_views(host, &project.root, &project.agents, None);
        let mut tasks = Vec::new();
        for root in known_roots(host) {
            if root == project.root || !host.trust.window_trusted(&root).unwrap_or(false) {
                continue;
            }
            if host.window_project(&root).is_none()
                && !host.data_dir.join("agents").join(crate::project::project_key(&root)).is_dir() {
                continue;
            }
            if let Ok(manager) = self.resolve_project_agents(host, &root) {
                tasks.extend(self.attach_views(host, &root, &manager, Some(key)));
            }
        }
        tasks
    }

    pub(crate) fn session_target(&self, host: &Host, window: &str, target: Option<&Path>) -> IdeResult<Option<Arc<AgentManager>>> {
        let Some(target) = target else { return Ok(None) };
        if !desktop(host, window) {
            return Ok(None);
        }
        let scope = AutomationTaskScope::for_window(host, window);
        if !scope.include_chat_only {
            return Err(IdeError::invalid("project is not trusted"));
        }
        if target == Path::new("__openidea_independent_chat__") {
            return self.resolve_chat_agents(host).map(Some);
        }
        if !target.is_absolute() {
            return Ok(None);
        }
        let root = ide_core::canonicalize(target)?;
        if scope.allowed_roots.contains(&root) {
            return Ok(None);
        }
        if !known_roots(host).contains(&root) || !host.trust.window_trusted(&root)? {
            return Err(IdeError::invalid("Choose a trusted local project"));
        }
        let manager = self.resolve_project_agents(host, &root)?;
        self.attach_views(host, &root, &manager, None);
        Ok(Some(manager))
    }
}
