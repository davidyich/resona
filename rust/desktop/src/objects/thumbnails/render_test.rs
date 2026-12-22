use super::*;
use anyhow::{Result, ensure};
use uuid::Uuid;

pub(in crate::objects) fn start(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx,|app,cx|->Result<()>{
        app.current=None;
        app.page=crate::Page::Objects;
        app.objects.graph_mode=false;
        app.objects.filter.clear();
        app.objects.filter.toggle("file");
        let entry=Entry::new("meeting","Temporary screenshots");
        let id=entry.id.clone();
        let lib=&mut app.profile.library;
        lib.put(entry)?;
        let mut data=std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8,8,image::Rgba([255,0,50,255])).write_to(&mut data,image::ImageFormat::Png)?;
        let bytes=data.into_inner();
        let mut topics=vec![];
        for i in 0..20 {
            let file=Uuid::new_v4().to_string();
            lib.add_attachment(&id,&file,&bytes,Some(&bytes))?;
            topics.push(json!({"id":format!("image-{i}"),"title":format!("Screenshot {i}"),"type":"file","at":i,
                "file":{"id":file,"name":"fixture.png","mime":"image/png","size":bytes.len()}}));
        }
        lib.update(&id,json!({"status":"ready","objects":topics}))?;
        cx.notify();
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    Ok(())
}

pub(in crate::objects) fn verify(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    win.draw(cx).clear(cx);
    let cache = &root.read(cx).objects.thumbnails;
    ensure!(
        cache.loaded() > 0 && cache.files.len() < 20,
        "hidden thumbnails loaded {}/{} at {:?}",
        cache.loaded(),
        cache.files.len(),
        win.viewport_size()
    );
    let image = cache.files.iter().find_map(|p| p.image.as_ref()).unwrap();
    ensure!(image.as_bytes(0).unwrap().starts_with(&[50, 0, 255, 255]));
    Ok(())
}
