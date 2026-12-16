use domain::{Cost, Image, ImageFormat, SceneRef, Slug};
use ports::driving::{
    AppError, AppResult, DrawByHand, HandPlan, HandPrompt, NewPicture, Selection,
};

use crate::{Made, UseCases};

/// Stands where the model's name goes for a picture from another app.
const BY_HAND: &str = "by hand";

impl DrawByHand for UseCases {
    fn prompts(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<HandPlan> {
        let loaded = self.load(story, session)?;
        let selected = loaded.select(&selection)?;
        let mut outdated = loaded.outdated();
        outdated.retain(|name| selected.iter().all(|s| s.id != name.id));
        let mut scenes = Vec::new();
        for scene in selected {
            let (cast, prompt) = loaded.ready(scene)?;
            let sheets: Vec<_> = cast.iter().filter_map(|m| m.sheet).collect();
            for sheet in &sheets {
                // Never send the user to a file that is gone.
                self.pictures.load(&sheet.file)?;
            }
            scenes.push(HandPrompt {
                scene: scene.name(),
                prompt,
                sheets: sheets.into_iter().map(|s| s.file.clone()).collect(),
            });
        }
        Ok(HandPlan { scenes, outdated })
    }

    fn accept(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneRef,
        file: Vec<u8>,
    ) -> AppResult<NewPicture> {
        let loaded = self.load(story, session)?;
        let scene = loaded.scene(scene)?;
        let (_, prompt) = loaded.ready(scene)?;
        let image = Image::from_bytes(file)
            .filter(|i| i.format != ImageFormat::Svg)
            .ok_or(AppError::NotAPicture)?;
        let made = Made {
            by: BY_HAND,
            prompt,
            cost: Cost::ZERO,
        };
        self.add_picture(story, session, scene, &image, made)
    }
}
