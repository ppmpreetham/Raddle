use super::{
    config::{IVY_DEFAULT_CONF, WILDCARD},
    descriptor::{IvyTarget, Metadata},
    entities::{ComponentId, EdgeId},
    state::ResolveState,
};

fn maybe_add(metadata: &Metadata<'_>, selected: &mut Vec<usize>, candidate: usize) {
    let hierarchy = |index: usize| metadata.variants[index].ivy.map_or(&[][..], |ivy| ivy.hierarchy);
    let name = metadata.variants[candidate].name;
    if selected.iter().any(|&known| hierarchy(known).contains(&name)) {
        return;
    }
    selected.retain(|&known| !hierarchy(candidate).contains(&metadata.variants[known].name));
    selected.push(candidate);
}

impl<'a> ResolveState<'a> {
    pub fn select_ivy(
        &self,
        edge: EdgeId,
        target: ComponentId,
        metadata: &'a Metadata<'a>,
    ) -> Result<Vec<usize>, String> {
        let mut selected = Vec::new();
        let targets = self.edges[edge].dependency.options.ivy;
        if targets.is_empty() {
            let index = self.configuration(target, metadata, IVY_DEFAULT_CONF)?;
            maybe_add(metadata, &mut selected, index);
            return Ok(selected);
        }
        targets
            .iter()
            .try_for_each(|&ivy| self.find_matches(target, metadata, ivy, &mut selected))?;
        Ok(selected)
    }

    fn configuration(&self, target: ComponentId, metadata: &Metadata<'_>, name: &str) -> Result<usize, String> {
        metadata
            .variants
            .iter()
            .position(|variant| variant.name == name)
            .ok_or_else(|| {
                format!(
                    "A dependency was declared on configuration '{name}' of '{}' but no variant with that configuration name exists.",
                    self.component_display(target)
                )
            })
    }

    fn find_matches(
        &self,
        target: ComponentId,
        metadata: &Metadata<'_>,
        ivy: IvyTarget<'_>,
        selected: &mut Vec<usize>,
    ) -> Result<(), String> {
        let mut pattern = ivy.target;
        if let Some((preferred, fallback)) = pattern.split_once('(')
            && let Some(fallback) = fallback.strip_suffix(')')
        {
            if let Some(index) = metadata.variants.iter().position(|variant| variant.name == preferred) {
                maybe_add(metadata, selected, index);
                return Ok(());
            }
            pattern = fallback;
        }
        if pattern == WILDCARD {
            (0..metadata.variants.len())
                .filter(|&index| metadata.variants[index].ivy.is_some_and(|conf| conf.visible))
                .for_each(|index| maybe_add(metadata, selected, index));
            return Ok(());
        }
        let name = match pattern {
            "@" => ivy.pattern,
            "#" => ivy.from,
            other => other,
        };
        let index = self.configuration(target, metadata, name)?;
        maybe_add(metadata, selected, index);
        Ok(())
    }
}
