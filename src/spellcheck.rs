// SPDX-License-Identifier: GPL-3.0-or-later
//! Spell check setting. The engine checks spelling in text fields with the Windows spell checker
//! and has no switch for it, so when the setting is off a page script turns the HTML
//! `spellcheck` attribute off: on `<html>` (inherited by every field without its own value) and on
//! each field that gets focus (for fields that ask for spell checking themselves). The original
//! values are remembered, so switching the setting back on restores them.

/// Script for every page (run at document creation, and again in open tabs when the setting
/// changes; the last run wins).
pub fn script(on: bool) -> String {
    format!(
        r"(()=>{{try{{
const k=Symbol.for('ferrix.spellcheck');
const s=window[k]||(window[k]={{on:true,orig:new Map(),hooked:false}});
s.on={on};
const off=(el)=>{{if(!el||el.nodeType!==1)return;if(!s.orig.has(el))s.orig.set(el,el.getAttribute('spellcheck'));el.setAttribute('spellcheck','false');}};
const apply=()=>{{if(s.on)return;off(document.documentElement);off(document.activeElement);}};
if(s.on){{for(const[el,v]of s.orig){{if(v===null)el.removeAttribute('spellcheck');else el.setAttribute('spellcheck',v);}}s.orig.clear();}}
if(!s.hooked){{s.hooked=true;document.addEventListener('focusin',(e)=>{{if(!s.on){{off(document.documentElement);off(e.composedPath()[0]);}}}},true);}}
apply();
}}catch(e){{}}}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_carries_the_setting() {
        assert!(script(true).contains("s.on=true;"));
        assert!(script(false).contains("s.on=false;"));
    }

    #[test]
    fn script_is_one_safe_statement() {
        let s = script(false);
        assert!(s.starts_with("(()=>{try{") && s.ends_with("}catch(e){}})();"));
        // Shared state survives repeated runs (one focus listener only).
        assert!(s.contains("Symbol.for('ferrix.spellcheck')") && s.contains("s.hooked=true"));
    }
}
