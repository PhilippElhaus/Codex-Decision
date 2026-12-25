//! Version-pinned Codex assets. Keep each supported build's rollback separate.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Profile {
    pub(super) version: &'static str,
    pub(super) image: &'static str,
    pub(super) route: &'static str,
    pub(super) index_anchor: &'static str,
    pub(super) image_anchor: &'static str,
    pub(super) route_anchor: &'static str,
}

pub(super) const LEGACY: Profile = Profile {
    version: VERSION,
    image: IMAGE,
    route: ROUTE,
    index_anchor: INDEX_ANCHOR,
    image_anchor: IMAGE_ANCHOR,
    route_anchor: ROUTE_ANCHOR,
};

const CURRENT: Profile = Profile {
    version: "26.930.21537",
    image: "webview/assets/app-initial-4a6aff8486cb.js",
    route: "webview/assets/app-initial-3a8f7fe2e714.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-ecd0e676f54b.js\"></script>",
    image_anchor: "let o=KC(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function KG(){return vG(GG(),`useLocation() may be used only in the context of a <Router> component.`),$G.useContext(TK).location}",
};

const LATEST: Profile = Profile {
    version: "26.930.31730",
    image: "webview/assets/app-initial-7d34126aa1b5.js",
    route: "webview/assets/app-initial-ef6113854c2e.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-8f335a4dc3d3.js\"></script>",
    image_anchor: "let o=WC(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function JG(){return bG(qG(),`useLocation() may be used only in the context of a <Router> component.`),tK.useContext(DK).location}",
};

const OCTOBER_4: Profile = Profile {
    version: "26.930.41038",
    image: "webview/assets/app-initial-5df504dce500.js",
    route: "webview/assets/app-initial-ba53a9935f6c.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-64239a0fdf31.js\"></script>",
    image_anchor: "let o=HC(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: LATEST.route_anchor,
};

const OCTOBER_5: Profile = Profile {
    version: "26.930.51102",
    image: "webview/assets/app-initial-e8b5abd35a8c.js",
    route: "webview/assets/app-initial-6a7c0476c16a.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-832f192578ec.js\"></script>",
    image_anchor: "let o=VC(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function nq(){return OK(tq(),`useLocation() may be used only in the context of a <Router> component.`),lq.useContext(Fq).location}",
};

const OCTOBER_6: Profile = Profile {
    version: "26.930.61225",
    image: "webview/assets/app-initial-5120fa5fe295.js",
    route: "webview/assets/app-initial-efe028fd535e.js",
    index_anchor:
        "<script type=\"module\" crossorigin src=\"./assets/index-4017ebb039b8.js\"></script>",
    image_anchor: OCTOBER_5.image_anchor,
    route_anchor: OCTOBER_5.route_anchor,
};

const OCTOBER_7: Profile = Profile {
    version: "26.1002.51308",
    image: "webview/assets/app-initial-d277996860bb.js",
    route: "webview/assets/app-initial-f98e01875506.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-6f25c6e62c70.js\"></script>",
    image_anchor: OCTOBER_5.image_anchor,
    route_anchor: "function UG(){return hG(HG(),`useLocation() may be used only in the context of a <Router> component.`),ZG.useContext(CK).location}",
};

const OCTOBER_9: Profile = Profile {
    version: "26.1007.21434",
    image: "webview/assets/app-initial-c014f9ee4429.js",
    route: "webview/assets/app-initial-97d3534ad35f.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-6d5eb9bd4867.js\"></script>",
    image_anchor: "let o=rw(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function Wq(){return gq(Uq(),`useLocation() may be used only in the context of a <Router> component.`),Qq.useContext(wJ).location}",
};

const OCTOBER_21: Profile = Profile {
    version: "26.1021.22027",
    image: "webview/assets/use-plugins-74ac3ed173d4.js",
    route: "webview/assets/chunk-KS7C4IRE-c36c021bd659.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-7e47869603c2.js\"></script>",
    image_anchor: "let o=rt(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function W(){return c(Dt(),`useLocation() may be used only in the context of a <Router> component.`),K.useContext(ai).location}",
};

// The preview channel changes the entry and plugin modules, even when its host
// and router are byte-identical to the stable build. Keep their hashes separate.
const OCTOBER_21_PREVIEW: Profile = Profile {
    version: "26.51021.22027",
    image: "webview/assets/use-plugins-52fc2bccd2b9.js",
    index_anchor:
        "<script type=\"module\" crossorigin src=\"./assets/index-e622cadf605d.js\"></script>",
    ..OCTOBER_21
};

const NOVEMBER_11: Profile = Profile {
    version: "26.1111.21308",
    image: "webview/assets/app-initial-4f253310bfcc.js",
    route: "webview/assets/app-initial-2d019a54be8b.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-7e2959f2dcfe.js\"></script>",
    image_anchor: "let o=mT(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function YJ(){return xJ(JJ(),`useLocation() may be used only in the context of a <Router> component.`),iY.useContext(AY).location}",
};

const NOVEMBER_17: Profile = Profile {
    version: "26.1117.31558",
    image: "webview/assets/app-initial-b186ce0fe373.js",
    route: "webview/assets/app-initial-9b030145acd1.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-54f713a6d081.js\"></script>",
    image_anchor: "let o=cm(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function xJ(){return qq(bJ(),`useLocation() may be used only in the context of a <Router> component.`),AJ.useContext(rY).location}",
};

const NOVEMBER_23: Profile = Profile {
    version: "26.1123.101703",
    image: "webview/assets/app-initial-65c3bdb8e3fb.js",
    route: "webview/assets/app-initial-9a3ff6b52264.js",
    index_anchor: "<script type=\"module\" crossorigin src=\"./assets/index-573c090370c9.js\"></script>",
    image_anchor: "let o=Io(e);if(o==null)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function kJ(){return tJ(OJ(),`useLocation() may be used only in the context of a <Router> component.`),RJ.useContext(dY).location}",
};

// Rspack loads the router and image helpers from separate async chunks.
// Hook the application router, never a router inside an embedded script.
pub(super) const DECEMBER_9: Profile = Profile {
    version: "26.1209.32027",
    image: "webview/assets/async/545142.39c740fd11.js",
    route: "webview/assets/async/253394.e0dea74ef9.js",
    index_anchor: "<script type=\"module\" src=\"./assets/883398.12d9a6e686.js\"></script>",
    image_anchor: "let o=(0,s.IY)(e);if(null==o)return null;try{let e={path:o,hostId:t,conversationId:a,environmentId:i}",
    route_anchor: "function ty(){return w(tg(),\"useLocation() may be used only in the context of a <Router> component.\"),u.useContext(th).location}",
};

pub(super) const DECEMBER_15: Profile = Profile {
    version: "26.1215.22330",
    image: "webview/assets/async/381003.37239bdf01.js",
    route: "webview/assets/async/261412.ccc8692b54.js",
    index_anchor: "<script type=\"module\" src=\"./assets/883398.ea23aa2318.js\"></script>",
    image_anchor: "let o=s.I(e);if(null==o)return null;try{let e={path:o,hostId:t,conversationId:i,environmentId:a}",
    route_anchor: "function ty(){return R(tg(),\"useLocation() may be used only in the context of a <Router> component.\"),c.useContext(th).location}",
};

// These two Windows builds share the December 15 router and insertion points.
// The image chunk changed and each build has its own entry document.
const DECEMBER_15_41732: Profile = Profile {
    version: "26.1215.41732",
    image: "webview/assets/async/381003.62a084d197.js",
    ..DECEMBER_15
};

const DECEMBER_15_61830: Profile = Profile {
    version: "26.1215.61830",
    ..DECEMBER_15_41732
};

pub(super) const DECEMBER_18: Profile = Profile {
    version: "26.1218.51550",
    image: "webview/assets/async/386956.30903eecfd.js",
    route: "webview/assets/async/261412.a4f318dafb.js",
    image_anchor: "let o=d.I(e);if(null==o)return null;try{let e=await n.fetchQuery(g({path:o,hostId:t,conversationId:i,environmentId:a},r));",
    ..DECEMBER_15
};

fn december_15_hashes(
    index: &'static str,
    image: &'static str,
) -> [(&'static str, &'static str); 4] {
    [
        (
            HOST,
            "6359e39053a1a6973c0dd8dda7113ef8346b7418cb688187efb0d303363697c9",
        ),
        (INDEX, index),
        (IMAGE, image),
        (
            ROUTE,
            "a93053ed9a14f04e45b03cdd5206bfd789dba136493badda0bbe7cf2fc3f39bc",
        ),
    ]
}

pub(super) fn host_fragment(
    fragment: String,
    profile: Profile,
) -> Result<(&'static str, String), String> {
    let (anchor, receiver) = match profile.version {
        "26.1111.21308" => (
            "let a=e.onDidReceiveMessage(l=>{if(s.markMessageReceived(),l.type===\"chunked-message-ack\")",
            "let a=e.onDidReceiveMessage(l=>{{const u=l;",
        ),
        "26.1117.31558" | "26.1123.101703" => (
            "let a=t.onDidReceiveMessage(l=>{if(s.markMessageReceived(),l.type===\"chunked-message-ack\")",
            "let a=t.onDidReceiveMessage(l=>{{const u=l,e=t;",
        ),
        "26.1209.32027" | "26.1215.22330" | "26.1215.41732" | "26.1215.61830" | "26.1218.51550" => (
            "let a=r.onDidReceiveMessage(l=>{if(s.markMessageReceived(),l.type===\"chunked-message-ack\")",
            "let a=r.onDidReceiveMessage(l=>{{const u=l,e=r;",
        ),
        _ => return Ok((HOST_ANCHOR, fragment)),
    };
    let fragment = replace_once(&fragment, "let a=e.onDidReceiveMessage(u=>{", receiver)?;
    let fragment = replace_once(
        &fragment,
        "if(s.markMessageReceived(),u.type===\"chunked-message-ack\")",
        "}if(s.markMessageReceived(),l.type===\"chunked-message-ack\")",
    )?;
    Ok((anchor, fragment))
}

pub(super) const VERSIONS: &[&str] = &[
    VERSION,
    CURRENT.version,
    LATEST.version,
    OCTOBER_4.version,
    OCTOBER_5.version,
    OCTOBER_6.version,
    OCTOBER_7.version,
    OCTOBER_9.version,
    OCTOBER_21.version,
    OCTOBER_21_PREVIEW.version,
    NOVEMBER_11.version,
    NOVEMBER_17.version,
    NOVEMBER_23.version,
    DECEMBER_9.version,
    DECEMBER_15.version,
    DECEMBER_15_41732.version,
    DECEMBER_15_61830.version,
    DECEMBER_18.version,
];

pub(super) fn spec(version: &str) -> Result<Spec, String> {
    let (profile, hashes) = match version {
        VERSION => (LEGACY, ORIGINAL),
        "26.1218.51550" => (
            DECEMBER_18,
            [
                (
                    HOST,
                    "6b104133e2973c7d016cdad5df10169ff5e25090bdd56e56fe46e06398d6c55f",
                ),
                (
                    INDEX,
                    "fb9c728eed0993c8d54b928c4b7b775730d5a1d2e7f2d53380b66e1eae979339",
                ),
                (
                    IMAGE,
                    "3c69610c810f9ca15696f359fd444f25ca38cba2d229ac74008e197749084081",
                ),
                (
                    ROUTE,
                    "f2aa39476bf15e6a1bbde8be7cb67a0740c3d0fb9c54edc8b08d6addd1c5c333",
                ),
            ],
        ),
        "26.1209.32027" => (
            DECEMBER_9,
            [
                (
                    HOST,
                    "7bc09b5214230a0f601a08e2eadc4bf3c1a1dbd4ee581a34d59a6080cc9fb485",
                ),
                (
                    INDEX,
                    "bc525c37762fe41f7b995f5f762359b1e5f648abf2d0869b9fa73592b32142bb",
                ),
                (
                    IMAGE,
                    "e269ab7714821767dcd851f58133978a4c19d094b29dccfddfde71627a0bd2ee",
                ),
                (
                    ROUTE,
                    "15995b67e7c306ebc53353d99a14511a95db5dce4a788f4992fc471cf9d38a4d",
                ),
            ],
        ),
        "26.1215.22330" => (
            DECEMBER_15,
            december_15_hashes(
                "28b547a9020ac6dd6f5384409626662599169ef866d4a38aa924d1d90a572238",
                "cefe37bca1b94564fb640f4526d3e7c1d6350a083eb74c3979bc3b6859df68f6",
            ),
        ),
        "26.1215.41732" => (
            DECEMBER_15_41732,
            december_15_hashes(
                "a758fd4af7c92a0def62546200728b041612ca0f4ff4d2b92cb2ccc9ed09db55",
                "fc07d329fe4d316da02b28661f7cc463bc265bf07ffda571c2b3cd62a85c715f",
            ),
        ),
        "26.1215.61830" => (
            DECEMBER_15_61830,
            december_15_hashes(
                "522feb8469f35361d94fe6e4d497aef43d6afa27a885bc655deff204f345ee74",
                "fc07d329fe4d316da02b28661f7cc463bc265bf07ffda571c2b3cd62a85c715f",
            ),
        ),
        "26.1123.101703" => (
            NOVEMBER_23,
            [
                (
                    HOST,
                    "c679ff4004db7b7f6c0bfc6a8323d73e6367255855d68b50219b27e0d0489d1c",
                ),
                (
                    INDEX,
                    "3c38bea43aa05ac58fbe51eba4d37c53c23b3d064c6d91142bae5faabd2ccac1",
                ),
                (
                    IMAGE,
                    "6e27de7e7a8e871debbc2adbdd83d18816ab8873b395120295458deb1ca0a19f",
                ),
                (
                    ROUTE,
                    "66dfafc0a794dfd5e80df7a8d6a20d6cbe861b051b99029c35d0d3575a63a11a",
                ),
            ],
        ),
        "26.1117.31558" => (
            NOVEMBER_17,
            [
                (
                    HOST,
                    "5ca585366d43ce982a2782424a5508d44ef713bf9176631ce5914ae2a1a0b347",
                ),
                (
                    INDEX,
                    "e01c8d7fc77a383621687b53041b24ea8081a3b6887a6e43ac687ad0fdc9e683",
                ),
                (
                    IMAGE,
                    "466ac02169c0e70deefcb6a65ebfcdb2ac1bb670f9ef66cf1b59e9194d2d72e9",
                ),
                (
                    ROUTE,
                    "a61bbbae6c0f2a2cb132f6c14b46df432f15afe77bef6a2a923fd2c6c98324fa",
                ),
            ],
        ),
        "26.1111.21308" => (
            NOVEMBER_11,
            [
                (
                    HOST,
                    "aa93a1b5aaa79746f3b583133355c659a0f059ff98d1956adf9da0e4afbcf817",
                ),
                (
                    INDEX,
                    "51939fecadbc6d852d35760534f7b189c5c47e0ddf535842015988afe7c5ff70",
                ),
                (
                    IMAGE,
                    "d194a520632b7272edb4e67acc25f0ffa31662b20a99919ccebba09299320fb3",
                ),
                (
                    ROUTE,
                    "12dd47f0bd9b7ef49bfba7212a03a37178077124b92bd17a9713c27f01e5cd66",
                ),
            ],
        ),
        "26.51021.22027" => (
            OCTOBER_21_PREVIEW,
            [
                (
                    HOST,
                    "a9cc6736cd2c2d22f6cf43fc5763d5f8a873e4f741f522b44a600b1926f4e627",
                ),
                (
                    INDEX,
                    "a78f01df941157dbbfda76f333cd83472ba11c4820a46a377e9dad32b7a39670",
                ),
                (
                    IMAGE,
                    "2202f37925f74f3a815c6a8eb00b3333fdf67308a4294c9131cb95d7c0d06d9c",
                ),
                (
                    ROUTE,
                    "10eb7db01b2e65ba9f977a219dfee663fb9ac23fd3dde7c127d0269202ea10e9",
                ),
            ],
        ),
        "26.1021.22027" => (
            OCTOBER_21,
            [
                (
                    HOST,
                    "a9cc6736cd2c2d22f6cf43fc5763d5f8a873e4f741f522b44a600b1926f4e627",
                ),
                (
                    INDEX,
                    "d542fed64423f56c08a20554c842f7bc247642a718d7a8d797ee66de6959e9b1",
                ),
                (
                    IMAGE,
                    "117ca73a5317c5707f4038f535312f98a2a65a30668cff886f5a740167b6796c",
                ),
                (
                    ROUTE,
                    "10eb7db01b2e65ba9f977a219dfee663fb9ac23fd3dde7c127d0269202ea10e9",
                ),
            ],
        ),
        "26.1007.21434" => (
            OCTOBER_9,
            [
                (
                    HOST,
                    "a8069de80c8f8141481d033f94c3a95e1b59f399143cb2554d3f68469dfbe5b8",
                ),
                (
                    INDEX,
                    "0b6cd1d77fb1c374db06014ce82c829f5a58009d007188b1e742b34113d2db1f",
                ),
                (
                    IMAGE,
                    "aabbfa7c366706365a239b090ca1c657b6a0213d7287e54ef0a32d1b2e5ff6a0",
                ),
                (
                    ROUTE,
                    "47e9e488122cf37a6564ed57d11f499d9ac062b2e49db729091fe3c163a64b49",
                ),
            ],
        ),
        "26.1002.51308" => (
            OCTOBER_7,
            [
                (
                    HOST,
                    "bc0b44429768ea49c559c6a5524dcd710c500d6193f3bfe62c81cab75c18661c",
                ),
                (
                    INDEX,
                    "ffd11e54b3dec046e205149ab5dfc8a59586408a45bee49ca3911216395f0052",
                ),
                (
                    IMAGE,
                    "1c843016a1334d3848e3ae4931ca2e9dbb649918d7ca7f8ea90ef09775aaf7c1",
                ),
                (
                    ROUTE,
                    "3b764a42e5172e347f29ea33bb627feb7263c5e67a913ece6d2e8fe89dee8554",
                ),
            ],
        ),
        "26.930.21537" => (
            CURRENT,
            [
                (
                    HOST,
                    "241516830f7a2fa29ae50c7f5a3a4011f4964697f8d883631ab69ef40f683bab",
                ),
                (
                    INDEX,
                    "eafc05117680285d043b9563da23f60b4ee193dfd5791e775ea7551dca537a49",
                ),
                (
                    IMAGE,
                    "7b0f063dd4536543d7108a16c85e93a9a1d36dccf9cb20acc14c8f7749a17aee",
                ),
                (
                    ROUTE,
                    "80719bd99e56ddba2e832a53feb86292598078be9913ce344a592adc408ba135",
                ),
            ],
        ),
        "26.930.31730" => (
            LATEST,
            [
                (
                    HOST,
                    "5eb050f6c72ffdd60114e1e5f5800b8368353b6922e49abe19adde4782a03e9f",
                ),
                (
                    INDEX,
                    "b04c322b98347fe2c95fd9d21bde8943f842c8442c9b836213670b115cbf2e3e",
                ),
                (
                    IMAGE,
                    "e3c95feeed53805e5a7fbbac95c9d51747d74c270f407c1edb9b689f756bc7f2",
                ),
                (
                    ROUTE,
                    "68274a169d7cf58b09222494545353519818783239a769b7b7987e670415dbf7",
                ),
            ],
        ),
        "26.930.41038" => (
            OCTOBER_4,
            [
                (
                    HOST,
                    "3c914f0363ebd7f69c4bb6b888960220d43cdd15752f56d81b6645502bf1cf95",
                ),
                (
                    INDEX,
                    "cffa5e49fa5c642c64fef93fe02493589a45751b78941a3c814c63208e99dde4",
                ),
                (
                    IMAGE,
                    "0cc4e2c158dd9ebdd16501c821e00a68af2cbacf63cd2bf420beb23650a27443",
                ),
                (
                    ROUTE,
                    "05b1b959c54b0a489830f28a8dc86e0b217c346a93170e54221b73e2c17f5198",
                ),
            ],
        ),
        "26.930.51102" => (
            OCTOBER_5,
            [
                (
                    HOST,
                    "1f051b97e1388816133ba9a5070832bf77ccd3e47b47fbda88f7a3d0be809e40",
                ),
                (
                    INDEX,
                    "25f7fd9ff60dcf2434fbbc24ac9bad6ac8326824b1a85d6ddaefbd990de15b10",
                ),
                (
                    IMAGE,
                    "eec8f8b4ca288791c710c232fcc856c668def0d52e4d38627d6a6278015817b3",
                ),
                (
                    ROUTE,
                    "e20b37ac8135d4f08a11787db86f1a798536537f75ca6de69821709e1d9a12e9",
                ),
            ],
        ),
        "26.930.61225" => (
            OCTOBER_6,
            [
                (
                    HOST,
                    "1f051b97e1388816133ba9a5070832bf77ccd3e47b47fbda88f7a3d0be809e40",
                ),
                (
                    INDEX,
                    "26406f804f8aad62f2961095524c3e7ac1f8f20d14d0cce09f7ea42e6b621eab",
                ),
                (
                    IMAGE,
                    "3e661c7e7feaa43d23e70f990deaa0b67369dca6073a435e05964a5fb752d754",
                ),
                (
                    ROUTE,
                    "08e129f3c48cd331ea5de470a438a1a8bcd755e40cc607513d348026fe7014f9",
                ),
            ],
        ),
        _ => {
            return Err("unsupported Codex extension version; revalidate the composer patch".into())
        }
    };
    Ok(Spec::new(
        hashes
            .into_iter()
            .map(|(path, digest)| (path, digest.to_owned()))
            .collect(),
        profile,
    ))
}

pub(super) fn route_fragment(source: String, profile: Profile) -> String {
    if profile.version == VERSION {
        return source;
    }
    // Rebind only the pinned fragment, never search and replace Codex source.
    let december_15 = profile.route_anchor == DECEMBER_15.route_anchor;
    let (router, assert, in_router, react, context) = if december_15 {
        ("ty", "R", "tg", "c", "th")
    } else if profile.version == DECEMBER_9.version {
        ("ty", "w", "tg", "u", "th")
    } else if profile.version == NOVEMBER_23.version {
        ("kJ", "tJ", "OJ", "RJ", "dY")
    } else if profile.version == NOVEMBER_17.version {
        ("xJ", "qq", "bJ", "AJ", "rY")
    } else if profile.version == NOVEMBER_11.version {
        ("YJ", "xJ", "JJ", "iY", "AY")
    } else if [OCTOBER_21.version, OCTOBER_21_PREVIEW.version].contains(&profile.version) {
        ("W", "c", "Dt", "K", "ai")
    } else if profile.version == OCTOBER_9.version {
        ("Wq", "gq", "Uq", "Qq", "wJ")
    } else if profile.version == OCTOBER_7.version {
        ("UG", "hG", "HG", "ZG", "CK")
    } else if [OCTOBER_5.version, OCTOBER_6.version].contains(&profile.version) {
        ("nq", "OK", "tq", "lq", "Fq")
    } else if [LATEST.version, OCTOBER_4.version].contains(&profile.version) {
        ("JG", "bG", "qG", "tK", "DK")
    } else {
        ("KG", "vG", "GG", "$G", "TK")
    };
    source
        .replace("vK", router)
        .replace("WG", assert)
        .replace("_K", in_router)
        .replace("TK", react)
        .replace("ZK", context)
}
