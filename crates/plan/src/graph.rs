use fixedbitset::FixedBitSet;
use indexmap::IndexMap;
use raddle_model::{Build, Builtin, Path, Relation, Role, TaskId, TaskSpec, Work};
use raddle_rows::Rows;
use smallvec::SmallVec;
use typed_index_collections::TiVec;

pub type Ordinal = usize;
pub type Entries = IndexMap<TaskId, Ordinal>;

pub struct Graph<'a> {
    build: &'a Build,
    entries: Entries,
    included: FixedBitSet,
    finalizes: Rows<TaskId, TaskId>,
    ordinals: TiVec<TaskId, Option<Ordinal>>,
}

impl<'a> Graph<'a> {
    pub fn discover(build: &'a Build, entries: Entries, excluded: &FixedBitSet) -> Self {
        let tasks = build.tasks();
        let mut included = FixedBitSet::with_capacity(tasks.ids().len());
        let mut pending = entries.keys().copied().collect::<Vec<_>>();
        while let Some(task) = pending.pop() {
            if excluded.contains(task.into()) || included.put(task.into()) {
                continue;
            }
            pending.extend(tasks.related(task, Relation::DependsOn));
            pending.extend(tasks.related(task, Relation::FinalizedBy));
        }
        let finalizes = Rows::grouped(
            tasks.ids().len(),
            included.ones().map(TaskId::from).flat_map(|task| {
                tasks
                    .related(task, Relation::FinalizedBy)
                    .iter()
                    .filter(|&&finalizer| included.contains(finalizer.into()))
                    .map(move |&finalizer| (finalizer, task))
            }),
        );
        let mut graph = Self {
            build,
            entries,
            included,
            finalizes,
            ordinals: TiVec::from(vec![None; tasks.ids().len()]),
        };
        graph.inherit_ordinals();
        graph
    }

    fn inherit_ordinals(&mut self) {
        let mut pending = self
            .entries
            .iter()
            .filter(|&(&task, _)| self.includes(task))
            .map(|(&task, &ordinal)| (task, ordinal))
            .collect::<SmallVec<[_; 16]>>();
        while let Some((task, ordinal)) = pending.pop() {
            if self.ordinals[task].is_some_and(|current| current <= ordinal) {
                continue;
            }
            self.ordinals[task] = Some(ordinal);
            pending.extend(self.hard_successors(task).map(|successor| (successor, ordinal)));
        }
    }

    pub fn requested(&self) -> impl Iterator<Item = TaskId> {
        self.entries.keys().copied()
    }

    pub fn ordinal(&self, task: TaskId) -> Option<Ordinal> {
        self.ordinals[task]
    }

    pub fn is_reachable(&self, task: TaskId) -> bool {
        self.ordinals[task].is_some()
    }

    pub fn tasks(&self) -> impl Iterator<Item = TaskId> {
        self.included.ones().map(TaskId::from)
    }

    pub fn task_count(&self) -> usize {
        self.build.tasks().ids().len()
    }

    pub fn includes(&self, task: TaskId) -> bool {
        self.included.contains(task.into())
    }

    pub fn declared_dependencies(&self, task: TaskId) -> usize {
        self.build.tasks().related(task, Relation::DependsOn).len()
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
        self.finalizes.get(task)
    }

    pub fn hard_successors(&self, task: TaskId) -> impl Iterator<Item = TaskId> + use<'_, 'a> {
        self.finalizes
            .get(task)
            .iter()
            .copied()
            .chain(self.related(task, Relation::MustRunAfter))
            .chain(self.related(task, Relation::DependsOn))
    }
}

pub const fn builtin(spec: &TaskSpec) -> Option<Builtin> {
    match spec.work() {
        Work::Builtin(builtin) => Some(builtin),
        Work::Disabled | Work::Lifecycle | Work::Action(_) | Work::Invalid(_) => None,
    }
}

pub const fn implies_subprojects(spec: &TaskSpec) -> bool {
    builtin(spec).is_some()
}
