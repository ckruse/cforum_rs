use cf_domains::media::ListedImage;
use cf_domains::paths as domain_paths;
use cf_domains::policies::{DeleteImage, Policy};

use crate::middlewares::context::Ctx;
use crate::paths;

pub struct ImageView {
    pub image: ListedImage,
    pub thumb_url: String,
    pub owner_url: Option<String>,
    pub details_url: String,
    pub delete_url: Option<String>,
}

pub fn image_view(ctx: &Ctx, image: ListedImage) -> ImageView {
    let thumb_url = format!("{}?size=thumb", domain_paths::image_url(&ctx.config, &image.filename));
    let owner_url = image.owner_id.map(|owner_id| paths::user_url(ctx, owner_id));
    let details_url = domain_paths::image_details_url(&ctx.config, image.medium_id);

    ImageView {
        thumb_url,
        owner_url,
        details_url,
        delete_url: delete_url(ctx, image.medium_id),
        image,
    }
}

pub fn delete_url(ctx: &Ctx, medium_id: i64) -> Option<String> {
    if DeleteImage::new(ctx.actor()).allowed() {
        Some(domain_paths::delete_image_url(&ctx.config, medium_id))
    } else {
        None
    }
}
