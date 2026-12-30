//! Optional, local-only check. Does not display, copy or log reference pixels.
use maa_xxl::inspect::{open_png, Profile};
use std::path::Path;

fn main() -> Result<(), String> {
    let root = Path::new("参考/MAA");
    let pack = Profile::load(Path::new("dist/demo/zh-Hans/profile.json"))?;
    assert!(pack.synthetic());
    for file in ["shot1.png", "shot1_half.png", "sanity.png"] {
        let image = open_png(&root.join("shots").join(file))?;
        let report = pack.inspect(&image);
        assert!(report.starts_with("无法判断") && !report.contains("可领"));
        if file != "sanity.png" {
            assert!(report.contains("页面标记"), "must reach page comparison");
        }
        println!("PASS {}×{} · {report}", image.width, image.height);
    }
    Ok(())
}
