use super::{Insight, Row, Variant, builder::ComponentId, descriptor::Attribute};

impl Insight<'_, '_> {
    pub(super) fn variants(
        &self,
        component: ComponentId,
        dependency: &[Attribute<'_>],
    ) -> (Vec<Variant>, Vec<Variant>) {
        let resolution = self.resolution;
        let requested = resolution
            .consumer()
            .iter()
            .filter(|(name, _)| !dependency.iter().any(|(known, _)| known == name))
            .chain(dependency)
            .copied()
            .collect::<Vec<_>>();
        let variant = |(name, provided): (&str, &[Attribute<'_>])| Variant {
            name: name.to_owned(),
            rows: rows(provided, &requested),
        };
        let selected = resolution
            .selected_variants(component)
            .map(|node| (resolution.variant_name(node), resolution.variant_attributes(node)))
            .map(variant)
            .collect::<Vec<_>>();
        let mut unselected = resolution
            .component_variants(component)
            .filter(|_| self.all_variants)
            .filter(|(name, _)| !selected.iter().any(|known| known.name == *name))
            .map(variant)
            .collect::<Vec<_>>();
        unselected.sort_by(|left, right| left.name.cmp(&right.name));
        (selected, unselected)
    }
}

fn rows(provided: &[Attribute<'_>], requested: &[Attribute<'_>]) -> Vec<Row> {
    let row = |name: &str, provided: String, requested: String, requested_only: bool| Row {
        name: name.to_owned(),
        provided,
        requested,
        requested_only,
    };
    let mut only = Vec::new();
    let mut both = Vec::new();
    provided.iter().for_each(
        |&(name, value)| match requested.iter().find(|(known, _)| *known == name) {
            Some(&(_, wanted)) => both.push(row(name, value.to_string(), wanted.to_string(), false)),
            None => only.push(row(name, value.to_string(), String::new(), false)),
        },
    );
    let mut wanted = requested
        .iter()
        .filter(|(name, _)| !provided.iter().any(|(known, _)| known == name))
        .map(|&(name, value)| row(name, String::new(), value.to_string(), true))
        .collect::<Vec<_>>();
    [&mut only, &mut both, &mut wanted]
        .into_iter()
        .for_each(|rows| rows.sort_by(|left, right| left.name.cmp(&right.name)));
    only.append(&mut both);
    only.append(&mut wanted);
    only
}
