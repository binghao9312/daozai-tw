//! 簡體轉臺灣繁體（只轉字形，不改用語）。
//!
//! 做法與 OpenCC 的 `s2tw` 相同，分兩個階段：先以詞組、再以單字做最長匹配把簡體轉成繁體，
//! 再把臺灣用字（例如 着→著）套在整段輸出上。詞庫出自 OpenCC（Apache-2.0），
//! 由 `scripts/gen-s2t.py` 產生到 `assets/s2t/`，內容與 OpenCC 完全一致。
//!
//! 完整詞組表（約 4.9 萬條）建起來要 3 MB 左右，而每首歌只需要轉一次，所以用 [`Converter::new`]
//! 要用時才建、用完即釋放，不常駐記憶體。
//!
//! 歌詞庫（LRCLIB）常見簡體歌詞，臺灣版統一顯示繁體；是否轉換由 [`Converter::mostly_simplified`] 判斷，
//! 已經是繁體的文字不會被碰，免得把「皇后」「公里」這類繁體裡本來就正確的字轉壞。
use std::collections::{HashMap,HashSet};

const CHARACTERS:&str=include_str!("../assets/s2t/characters.tsv");
const PHRASES:&str=include_str!("../assets/s2t/phrases.tsv");
const VARIANTS:&str=include_str!("../assets/s2t/variants.tsv");

pub struct Converter {
    characters:HashMap<char,&'static str>,
    phrases:HashMap<&'static str,&'static str>,
    /// 詞組的字數，由長到短；最長匹配時依序嘗試。
    phrase_lengths:Vec<usize>,
    variants:HashMap<char,&'static str>,
    /// 簡體特有的字：簡轉繁時會被改掉，而且不是任何繁體字的輸出。
    simplified:HashSet<char>,
    /// 繁體特有的字：是簡轉繁的輸出，本身不會再被改。
    traditional:HashSet<char>,
}

/// 詞庫每行「來源<TAB>繁體」；檔案在 Windows 上可能被換成 CRLF，所以去掉行尾的 `\r`。
fn pairs(text:&'static str)->impl Iterator<Item=(&'static str,&'static str)> {
    text.lines().filter_map(|line|line.trim_end_matches('\r').split_once('\t')).filter(|(key,value)|!key.is_empty()&&!value.is_empty())
}

/// 只取單字的條目。
fn single_characters(text:&'static str)->impl Iterator<Item=(char,&'static str)> {
    pairs(text).filter_map(|(key,value)|{let mut chars=key.chars();let first=chars.next()?;chars.next().is_none().then_some((first,value))})
}

impl Converter {
    /// 解析內嵌的詞庫並建表。
    pub fn new()->Self {
        let characters:HashMap<char,&'static str>=single_characters(CHARACTERS).collect();
        let phrases:HashMap<&'static str,&'static str>=pairs(PHRASES).collect();
        let mut phrase_lengths:Vec<usize>=phrases.keys().map(|key|key.chars().count()).collect();
        phrase_lengths.sort_unstable_by(|a,b|b.cmp(a));phrase_lengths.dedup();
        let variants=single_characters(VARIANTS).collect();
        let traditional:HashSet<char>=characters.values().flat_map(|value|value.chars()).filter(|c|!characters.contains_key(c)).collect();
        let simplified:HashSet<char>=characters.keys().copied().filter(|c|!traditional.contains(c)).collect();
        Self{characters,phrases,phrase_lengths,variants,simplified,traditional}
    }

    /// 簡體轉臺灣繁體：詞組優先、再逐字，最後套臺灣用字。
    pub fn to_traditional(&self,text:&str)->String {
        let chars:Vec<(usize,char)>=text.char_indices().collect();
        let mut converted=String::with_capacity(text.len());
        let mut index=0;
        'next:while index<chars.len() {
            for &length in &self.phrase_lengths {
                if index+length>chars.len() {continue;}
                let start=chars[index].0;
                let end=chars.get(index+length).map_or(text.len(),|(offset,_)|*offset);
                if let Some(phrase)=self.phrases.get(&text[start..end]) {
                    converted.push_str(phrase);index+=length;continue 'next;
                }
            }
            let ch=chars[index].1;
            match self.characters.get(&ch) {Some(traditional)=>converted.push_str(traditional),None=>converted.push(ch)}
            index+=1;
        }
        // 第二階段：臺灣用字套在整段輸出上（含沒被簡轉繁改動的字）。
        let mut out=String::with_capacity(converted.len());
        for ch in converted.chars() {
            match self.variants.get(&ch) {Some(variant)=>out.push_str(variant),None=>out.push(ch)}
        }
        out
    }

    /// 這些文字是不是以簡體為主：簡體特有字至少 3 個，且不少於繁體特有字的 2 倍。
    /// 「后」「里」「干」這類簡繁共用的字不會算成簡體特有字。
    pub fn mostly_simplified<'a>(&self,texts:impl IntoIterator<Item=&'a str>)->bool {
        let (mut simplified,mut traditional)=(0usize,0usize);
        for ch in texts.into_iter().flat_map(str::chars) {
            if self.simplified.contains(&ch) {simplified+=1;} else if self.traditional.contains(&ch) {traditional+=1;}
        }
        simplified>=3 && simplified>=traditional*2
    }
}

/// 臺灣常用說法：簡轉繁之後再換用語（例如 支持→支援、設備→裝置）。只用在外掛與市集這類簡體作者撰寫的文字，
/// 島仔自己的介面字串已在原始碼裡寫成臺灣用語。單次掃描、最長匹配，換出來的字不會再被其他詞條改動。
const TAIWAN_TERMS:&[(&str,&str)]=&[("服務器","伺服器"),("網絡","網路"),("信息","資訊"),("軟件","軟體"),("硬件","硬體"),("設備","裝置"),("兼容","相容"),("支持","支援"),("搜索","搜尋"),("圖標","圖示"),("點擊","點選"),("打開","開啟"),("菜單","選單"),("視頻","影片"),("屏幕","螢幕"),("全屏","全螢幕"),("鼠標","滑鼠"),("默認","預設"),("設置","設定"),("數據","資料"),("緩存","快取"),("內存","記憶體"),("登錄","登入"),("賬號","帳號"),("賬戶","帳戶"),("客戶端","用戶端"),("用戶","使用者"),("實時","即時"),("插件","外掛"),("質量","品質"),("獲取","取得"),("運行","執行"),("窗口","視窗"),("添加","新增"),("刷新","重新整理"),("在線","線上"),("攝像頭","攝影機"),("硬盤","硬碟"),("磁盤","磁碟"),("鏈接","連結"),("二維碼","QR 碼"),("短信","簡訊"),("性能","效能"),("文件夾","資料夾"),("創建","建立"),("保存","儲存"),("導出","匯出"),("導入","匯入"),("加載","載入"),("界面","介面"),("文本","文字"),("字體","字型"),("激活","啟用"),("卸載","解除安裝"),("局域網","區域網路")];

fn taiwan_terms(text:&str)->String {
    use std::sync::OnceLock;
    static TABLE:OnceLock<(HashMap<&'static str,&'static str>,Vec<usize>)>=OnceLock::new();
    let (table,lengths)=TABLE.get_or_init(||{
        let table:HashMap<_,_>=TAIWAN_TERMS.iter().copied().collect();
        let mut lengths:Vec<usize>=table.keys().map(|key|key.chars().count()).collect();
        lengths.sort_unstable_by(|a,b|b.cmp(a));lengths.dedup();
        (table,lengths)
    });
    let chars:Vec<(usize,char)>=text.char_indices().collect();
    let mut out=String::with_capacity(text.len());
    let mut index=0;
    'next:while index<chars.len() {
        for &length in lengths {
            if index+length>chars.len() {continue;}
            let start=chars[index].0;
            let end=chars.get(index+length).map_or(text.len(),|(offset,_)|*offset);
            if let Some(term)=table.get(&text[start..end]) {out.push_str(term);index+=length;continue 'next;}
        }
        out.push(chars[index].1);index+=1;
    }
    out
}

fn shared()->&'static Converter {
    static CONVERTER:std::sync::OnceLock<Converter>=std::sync::OnceLock::new();
    CONVERTER.get_or_init(Converter::new)
}

/// 文字裡有簡體特有字。ID、網址、純英數與已是繁體的文字都不算。
pub fn is_simplified(text:&str)->bool {
    !text.is_ascii() && text.chars().any(|ch|shared().simplified.contains(&ch))
}

/// 顯示用的簡轉繁：外掛市集目錄、外掛清單與外掛輸出多由簡體作者撰寫，臺灣版在畫面上統一顯示繁體與臺灣用語。
///
/// 只在畫面上用：外掛清單、市集目錄、快照與外掛輸出都保留原文，驗證、比對、打包與回傳給外掛的值不經過這裡。
/// `simplified_source` 表示整個外掛已判定為簡體來源（見 [`is_simplified`]），此時連「刷新」「信息」這類
/// 不含簡體特有字的詞也換成臺灣用語；否則只轉含簡體特有字的字串，已是繁體的作者文字原樣返回。
/// 結果冪等；詞庫第一次用到才建立並常駐，轉過的字串放進快取，外掛每次刷新不必重算。
pub fn localize(text:&str,simplified_source:bool)->String {
    use std::sync::{Mutex,OnceLock};
    static CACHE:OnceLock<Mutex<HashMap<(bool,String),String>>>=OnceLock::new();
    if text.is_ascii() {return text.to_owned();}
    let key=(simplified_source,text.to_owned());
    let cache=CACHE.get_or_init(Default::default);
    if let Some(hit)=cache.lock().ok().and_then(|map|map.get(&key).cloned()) {return hit;}
    let converted=if simplified_source||is_simplified(text) {taiwan_terms(&shared().to_traditional(text))} else {text.to_owned()};
    if let Ok(mut map)=cache.lock() {
        if map.len()>4096 {map.clear();}
        map.insert(key,converted.clone());
    }
    converted
}

/// 單獨一段文字的顯示轉換，以這段文字本身判斷是否為簡體來源。
pub fn display(text:&str)->String {localize(text,false)}

/// [`localize`] 的借用版本，給外掛名稱、作者、設定標籤、市集目錄這類數量有限的文字：
/// 轉換結果常駐不釋放，讓既有回傳 `&str` 的介面不必改型別。外掛每次刷新的輸出不要用這個。
pub fn shown(text:&str,simplified_source:bool)->&str {
    use std::sync::{Mutex,OnceLock};
    static KEPT:OnceLock<Mutex<HashMap<(bool,String),&'static str>>>=OnceLock::new();
    if text.is_ascii()||!simplified_source&&!is_simplified(text) {return text;}
    let Ok(mut map)=KEPT.get_or_init(Default::default).lock() else {return text;};
    let key=(simplified_source,text.to_owned());
    if let Some(&hit)=map.get(&key) {return hit;}
    let converted=localize(text,simplified_source);
    if converted==text {return text;}
    let kept:&'static str=Box::leak(converted.into_boxed_str());
    map.insert(key,kept);
    kept
}

/// 含 `{綁定名}` 佔位符的畫布文字：只轉佔位符以外的部分，佔位符原樣保留（切法與畫布求值相同）。
pub fn localize_template(text:&str,simplified_source:bool)->String {
    if !text.contains('{') {return localize(text,simplified_source);}
    let mut out=String::with_capacity(text.len());
    for segment in text.split_inclusive('}') {
        match segment.strip_suffix('}').and_then(|body|body.rsplit_once('{')) {
            Some((prefix,name))=>{out.push_str(&localize(prefix,simplified_source));out.push('{');out.push_str(name);out.push('}');}
            None=>out.push_str(&localize(segment,simplified_source)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_converts_only_simplified_text_and_is_idempotent() {
        assert_eq!(display("现货金价"),"現貨金價");
        assert_eq!(display("服务器监视"),"伺服器監視");
        assert_eq!(display("支持搜索和设置，兼容蓝牙设备"),"支援搜尋和設定，相容藍牙裝置");
        assert_eq!(display("请在客户端里登录用户账号"),"請在用戶端裡登入使用者帳號","客戶端→用戶端 不能再被 用戶→使用者 改掉");
        assert_eq!(display("感謝支持"),"感謝支持","原本就是繁體的作者文字不換用語");
        assert_eq!(display("頭髮 皇后 公里"),"頭髮 皇后 公里","已是繁體的文字不能被改");
        assert_eq!(display("example.payday"),"example.payday");
        assert_eq!(display(&display("在状态页查看比特币现货价格")),display("在状态页查看比特币现货价格"));
        assert_eq!(display("刷新"),"刷新","單看兩個字分不出簡繁，不換");
    }

    #[test]
    fn simplified_source_converts_shared_words_and_keeps_placeholders() {
        assert!(is_simplified("设备信息") && !is_simplified("信息") && !is_simplified("example.id"));
        assert_eq!(localize("信息",true),"資訊");
        assert_eq!(localize("自动刷新中",false),"自動重新整理中");
        assert_eq!(localize("保存",true),"儲存");
        assert_eq!(shown("设备",true),"裝置");
        assert_eq!(shown("信息",false),"信息");
        let id="example.id";
        assert!(std::ptr::eq(shown(id,true),id),"不需轉換時直接借用原文");
        assert_eq!(localize_template("进度 {进度} / {总数}个",true),"進度 {进度} / {总数}個");
        assert_eq!(localize_template("剩余 {a",true),"剩餘 {a");
    }

    #[test]
    fn converts_common_lyric_characters_and_keeps_ambiguous_ones_right() {
        let converter=Converter::new();
        for (simplified,traditional) in [
            ("我对着流星","我對著流星"),
            ("祈祷时专心","祈禱時專心"),
            ("为爱飞行 脱离地心引力的热情","為愛飛行 脫離地心引力的熱情"),
            ("万里无云 天很清","萬里無雲 天很清"),
            // 一個簡體字對應多個繁體字：靠詞組分辨。
            ("头发 发现 后来 皇后","頭髮 發現 後來 皇后"),
            ("干净 里面 一只鸟","乾淨 裡面 一隻鳥"),
            ("我们在这里等你","我們在這裡等你"),
            // 詞組之間不能互相搶字：「想念」不能被「念的」之類吃掉，「那只是」不能變成「那隻是」。
            ("想念的心 思念的旺季","想念的心 思念的旺季"),
            ("那只是偶尔醉意 别人不会了解","那只是偶爾醉意 別人不會了解"),
            // 臺灣用字：沒被簡轉繁改動的字也要套。
            ("着急 睡着了","著急 睡著了"),
            ("Hello 123, 你好!","Hello 123, 你好!"),
        ] {
            assert_eq!(converter.to_traditional(simplified),traditional,"{simplified}");
        }
        assert_eq!(converter.to_traditional(""),"");
    }

    #[test]
    fn already_traditional_text_is_left_alone_by_the_detector() {
        let converter=Converter::new();
        let traditional=["我對著流星","祈禱時專心","為愛飛行 脫離地心引力的熱情","皇后 公里 王后 天干"];
        assert!(!converter.mostly_simplified(traditional),"繁體不能被判成簡體");
        let simplified=["我对着流星","祈祷时专心","为爱飞行 脱离地心引力的热情"];
        assert!(converter.mostly_simplified(simplified));
        // 太短或只有一兩個簡體字：不判成簡體，免得亂轉。
        assert!(!converter.mostly_simplified(["爱你"]));
        assert!(!converter.mostly_simplified(["一二三 abc"]));
        // 簡繁混雜時看誰多：繁體為主的不轉。
        assert!(!converter.mostly_simplified(["我對著流星祈禱 為愛飛行 脫離地心引力","说","对","们"]));
    }

    #[test]
    fn table_covers_longest_phrases_without_panicking_on_boundaries() {
        let converter=Converter::new();
        // 詞組貼在字串兩端、連續詞組、非 CJK 夾雜，都不能越界或漏字。
        assert_eq!(converter.to_traditional("万里"),"萬里");
        assert_eq!(converter.to_traditional("万里无云万里"),"萬里無雲萬里");
        assert_eq!(converter.to_traditional("a头发b"),"a頭髮b");
        assert_eq!(converter.to_traditional("😀头发😀"),"😀頭髮😀");
        assert!(converter.phrase_lengths.windows(2).all(|pair|pair[0]>pair[1]),"長度要由長到短、不重複");
        assert!(converter.characters.len()>3000&&converter.phrases.len()>40000&&!converter.variants.is_empty());
    }
}
