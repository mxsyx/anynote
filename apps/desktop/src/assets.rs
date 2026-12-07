use gpui_kit::{
    AssetSource, Result, SharedString, Styled, assets::IconName, component::Icon, rems,
};
use std::borrow::Cow;

mod symbols;

gpui_kit::assets::icon_assets!(
    AdditionalIconAssets,
    [Monitor, ReplaceAll, RotateCcw, Sigma, SquareSigma]
);

pub(crate) fn toolbar_icon(icon: IconName) -> Icon {
    Icon::new(icon).size(rems(17. / 16.))
}

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = symbols::SYMBOLS
            .iter()
            .find(|(icon, _)| icon.path().as_ref() == path)
        {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = AdditionalIconAssets.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(AdditionalIconAssets.list(path)?);
        paths.extend(
            symbols::SYMBOLS
                .iter()
                .map(|(icon, _)| icon.path())
                .filter(|name| name.starts_with(path)),
        );
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::AppAssets;
    use gpui_kit::AssetSource;

    #[test]
    fn material_symbols_load_as_svg() {
        for icon in super::symbols::SYMBOLS
            .iter()
            .map(|(icon, _)| *icon)
            .chain([
                gpui_kit::assets::IconName::Monitor,
                gpui_kit::assets::IconName::Sigma,
                gpui_kit::assets::IconName::SquareSigma,
            ])
        {
            let path = icon.path();
            let bytes = AppAssets
                .load(&path)
                .unwrap_or_else(|error| panic!("{path}: {error}"))
                .unwrap_or_else(|| panic!("missing icon: {path}"));
            let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default())
                .unwrap_or_else(|error| panic!("{path}: {error}"));
            assert!(!tree.root().children().is_empty(), "empty icon: {path}");
        }
    }
}
