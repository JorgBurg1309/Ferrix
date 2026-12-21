// SPDX-License-Identifier: GPL-3.0-or-later
//! Picture-in-picture: the script that moves a page's video into (or out of) the floating
//! picture-in-picture window. Used by the app menu (works on sites with their own video player and
//! context menu) and by the page menu when the engine has no native command for it.

/// Script for the page: leave picture-in-picture when it is on; otherwise pop out the video at
/// `point` (physical pixels in the page view, from a right-click), or else the largest visible
/// video, preferring one that is playing. Evaluates to "on", "off", "none" or "error: ...".
pub fn toggle_script(point: Option<(i32, i32)>) -> String {
    let point = match point {
        Some((x, y)) => format!("[{x},{y}]"),
        None => "null".to_string(),
    };
    format!(
        r"(() => {{
  if (!document.pictureInPictureEnabled) return 'error: not supported';
  if (document.pictureInPictureElement) {{
    document.exitPictureInPicture().catch(() => {{}});
    return 'off';
  }}
  const pt = {point};
  let v = null;
  if (pt) {{
    const r = window.devicePixelRatio || 1;
    for (const e of document.elementsFromPoint(pt[0] / r, pt[1] / r)) {{
      if (e instanceof HTMLVideoElement) {{ v = e; break; }}
    }}
  }}
  if (!v) {{
    let best = 0;
    for (const e of document.querySelectorAll('video')) {{
      const b = e.getBoundingClientRect();
      if (e.readyState < 1 || b.width < 2 || b.height < 2) continue;
      const score = b.width * b.height * (e.paused ? 1 : 4);
      if (score > best) {{ best = score; v = e; }}
    }}
  }}
  if (!v) return 'none';
  v.requestPictureInPicture().catch(e => console.warn('Ferrix picture in picture:', e.message));
  return 'on';
}})()"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_is_passed_in() {
        assert!(toggle_script(Some((120, 45))).contains("const pt = [120,45];"));
        assert!(toggle_script(None).contains("const pt = null;"));
    }

    #[test]
    fn script_is_one_expression() {
        let s = toggle_script(None);
        assert!(s.starts_with("(() => {") && s.ends_with("})()"));
        assert!(s.contains("exitPictureInPicture") && s.contains("requestPictureInPicture"));
    }
}
