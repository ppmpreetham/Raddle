use fixedbitset::FixedBitSet;
use indexmap::IndexSet;
use raddle_model::{Build, Builtin, Path, Relation, Role, TaskId, TaskSpec, Work};
use typed_index_collections::TiVec;

pub struct Graph<'a> {
    build: &'a Build,
    included: FixedBitSet,
    finalizes: TiVec<TaskId, Vec<TaskId>>,
}

impl<'a> Graph<'a> {
    pub fn discover(build: &'a Build, entries: impl Iterator<Item = TaskId>, excluded: &IndexSet<TaskId>) -> Self {
        let tasks = build.tasks();
        let mut included = FixedBitSet::with_capacity(tasks.ids().count());
        let mut pending = entries.collect::<Vec<_>>();
        while let Some(task) = pending.pop() {
            if excluded.contains(&task) || included.put(task.into()) {
                continue;
            }
            pending.extend(tasks.related(task, Relation::DependsOn));
            pending.extend(tasks.related(task, Relation::FinalizedBy));
        }
        let mut finalizes = TiVec::from(vec![Vec::new(); tasks.ids().count()]);
        included.ones().map(TaskId::from).for_each(|task| {
            tasks
                .related(task, Relation::FinalizedBy)
                .iter()
                .filter(|&&finalizer| included.contains(finalizer.into()))
                .for_each(|&finalizer| finalizes[finalizer].push(task));
        });
        Self {
            build,
            included,
            finalizes,
        }
    }

    pub fn tasks(&self) -> impl Iterator<Item = TaskId> {
        self.included.ones().map(TaskId::from)
    }

    pub fn task_count(&self) -> usize {
        self.build.tasks().ids().count()
    }

    pub fn includes(&self, task: TaskId) -> bool {
        self.included.contains(task.into())
    }

    pub fn role(&self, task: TaskId) -> Option<Role> {
        self.build.tasks().spec(task).role()
    }

    pub fn builtin(&self, task: TaskId) -> Option<Builtin> {
        builtin(self.build.tasks().spec(task))
    }

    pub fn task_path(&self, task: TaskId) -> &'a Path {
        self.build.tasks().path(task)
    }

    pub fn related(&self, task: TaskId, relation: Relation) -> impl Iterator<Item = TaskId> + use<'_, 'a> {
        self.build
            .tasks()
            .related(task, relation)
            .iter()
            .copied()
            .filter(|&other| self.includes(other))
    }

    pub fn finalizes(&self, task: TaskId) -> &[TaskId] {
        &self.finalizes[task]
    }

    pub fn hard_successors(&self, task: TaskId) -> impl Iterator<Item = TaskId> + use<'_, 'a> {
        self.finalizes[task]
            .iter()
            .copied()
            .chain(self.related(task, Relation::MustRunAfter))
            .chain(self.related(task, Relation::DependsOn))
    }
}

pub const fn builtin(spec: &TaskSpec) -> Option<Builtin> {
    match spec.work() {
        Work::Builtin(builtin) => Some(builtin),
        Work::Disabled | Work::Lifecycle | Work::Command(_) => None,
    }
}

pub const fn implies_subprojects(spec: &TaskSpec) -> bool {
    builtin(spec).is_some()
}
