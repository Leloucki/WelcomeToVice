//! The passes of the title's the settings menu can leave out, by the hashes
//! of their shaders (as `VICTORY_SKIP_PIPELINES` has them).

use std::sync::OnceLock;

/// A pass: the variable it is kept under (1 drawn, 0 left out) and its shaders.
pub(super) struct Group {
    pub(super) var: &'static str,
    pub(super) hashes: &'static [&'static str],
}

#[rustfmt::skip]
const CLOUDS: &[&str] = &[
    "1f69e52b2cb228b9", "0908c3a85098c08c",
];

#[rustfmt::skip]
const BLUR: &[&str] = &[
    "9f3ecb8d133084bf", "51e19585b4753814", "aaabcd7a8ec90db8", "2a00e6082220d9a5",
];

#[rustfmt::skip]
const PARTICLES: &[&str] = &[
    "021dd840675c711d", "02263dc86a647657", "03ef29ab7cb99ba8", "074fa84214e9dd4e", "0835f9d8a449b6d5", "08b139450415cc8f",
    "0a013e360a7f138f", "0b4f762acbf2728b", "0d95120328f4575c", "0e238662f0c55cff", "0ea3fec1575ad506", "11bf217ad13edd7c",
    "12c6a9cfcdd2825e", "14939a08316d43be", "1521f43c684b5adb", "182cff15bd5d40a8", "1a15900b3a6c75ed", "1ccfa7eab9412547",
    "1f60579d3b8c2b61", "1fc275e1f758fde5", "20f6784dee01baf2", "26249499883f0c5f", "295756e11593d3cc", "2fff56ca41e3d28e",
    "3035313d3adefa69", "30e6a3acbecdee85", "3265a12df4ed4355", "33b48e2176b43a9a", "35e3a2f96ef2024d", "36a260315fdaaeab",
    "38f72e85160196cd", "3a529bcf7f5146bc", "3acee932639e421a", "3b525e61c78196d3", "3bcbc039655d0788", "3d0ee4f3aa00758c",
    "3d46fd20777ab845", "3e394e2c24cabfb5", "3e52c79fec47a8b3", "3e99089a460835ec", "4144eaa5e864f64c", "416d895bd9ae1b77",
    "424775d94fde2768", "443721b0c4395ab2", "4531c00ea6807b55", "48a8b21754bdd4c3", "49b4dfd1cd64ed85", "4bb6ceeea27c569d",
    "4eb407bd8e8d0223", "538b9a8954d9999e", "53d5053666960035", "54392d79b677ffcd", "570e19e3e06ea673", "5745ea12effca47f",
    "58f0a259fb78cd52", "5b224bc191a49362", "5bf3488ca5e1beea", "5ce53669b6641f61", "5f6dd944dc9fcc95", "617abdf6d571589a",
    "6209ff2b1ea89ef7", "6386a5af409846f1", "63b47ef5bfd9510c", "673d029218853c12", "69215f255f48116a", "6a17862db2c70793",
    "6e04fc4e6d670c25", "6eb86216ffb20365", "7178ccd2dd51e38e", "75c0dbd88cca7374", "767de2bc3ca104bb", "787b693fae9d6481",
    "787f4244fa1bac01", "7967b3e8df4315ab", "7c57728f39955bc3", "7db5e47410720eb3", "7f71ab5377fbb05d", "84115dd138edbac6",
    "84581e29e37f01ea", "85ed05c1914e0874", "8685d270d4c1b3bf", "86b47ff3923335d5", "88f532b7fabc8f1e", "891f290e2469b046",
    "8b2cc3b9953f7d3a", "8f3a0ba7f2a76e92", "8f84b28482aaeca9", "91a3cf8c2cec7347", "931e736b2a9cafab", "9406e4ef02b25339",
    "95f06771edbbdadf", "9752867aead60308", "9967a6af86d02337", "99c5d3f7a61df4c6", "9bd8ee867331df96", "9dc58fadcc4bb714",
    "9f0912ef5d6e1ecd", "a232d58698d8eb52", "a29ef015ff98409c", "a45c0c35a1db4774", "a7409731dc21f27a", "a78e8c4f764dc28c",
    "a7c111b5c2aae920", "aad44729dfb5ab59", "aaf136649fcb4f7f", "ac07c3001b48b523", "adb87c7e33905318", "af802d637a201df5",
    "b1178b30d09822cc", "b33b72bb2a0e920d", "b4d539f6fe55afe6", "b514f9ff216c9974", "b5dc3400a4d8f8ca", "b8ae60f67dfa9e72",
    "b8f9395d26c993e0", "bbf113417d4cc41f", "bc12a5ad842b0b03", "bc6538e9b50cb335", "bd350228eeadaffb", "bf05ff89f149bb54",
    "bfef34199fc4131c", "c4766162ebfaec33", "c4e9eac0a65e9be6", "c53dca87cf208240", "c5eee1b94c107f61", "c64526e08c450e6e",
    "c6544c69d3d9f73a", "c69cc7e93b396173", "c7da8f803ec1e5cf", "c94e30d0ed6155c2", "c9e9b04ef78e15d6", "cce3a9214780d45f",
    "ced4f64d8b188f1f", "ced8ea60b4def910", "cf5a248f8fcef0b4", "cf6a7269ef722b15", "cf9264a021fd83a4", "d05b9f17f4475a22",
    "d22a869dfacec2bb", "d231e2ab662b60a8", "d2ea1a5e87561205", "d6e4516d5e0c6a1c", "d7fb28dfd71c77b3", "d8b972eba2176c20",
    "db719792f915ee0b", "df9fc118aae537cf", "e00b95f571783508", "e162da2c20b2c059", "e20270c1ac00a4ae", "e3594def92bc4514",
    "e40174e01d7d84bf", "e44bde946a4c4a61", "e4ac47d37213eede", "e59eb1e0ff57d94d", "e7f58dcd8607399b", "e8abe4bc8705db73",
    "eb015646f6ddfd1b", "eb989edff37a39f2", "edd55e91a75e90a3", "edf1e21f71470f5d", "ee592505dd2e2d34", "ef8d349e75ba18d5",
    "f06c361ea1da9997", "f0b6bf19ac39ecaf", "f0f93211f593f37a", "f1406e86aae17e7e", "f49f67f82a4f3a7c", "f5531be9af77f7eb",
    "f5ae08ee9859334e", "f6836fb360c58f80", "f91db2ab85c9a0c9", "fafdfc90579f61ba", "fc272c7174127797", "fd6a4b5f36f1b4fe",
];

#[rustfmt::skip]
const FOAM: &[&str] = &[
    "0cc18df19a79be07", "1d86f4b84ea0e643", "2a0ff05e1e1fdf16", "2ebfffa31d7a2ec9", "339638518889d064", "3ec2ff9b1a34ce42",
    "47771f5b4c9e4012", "516bb275b1f2a881", "5290f42572ab4341", "61776c8eda82ca05", "708a1c73310a92d4", "72af7e8aad93c13b",
    "be54fcb6ed84d9d6", "e9896866b2917a9e",
];

#[rustfmt::skip]
const BLOOM: &[&str] = &[
    "5460ce5f3b925eee",
];

#[rustfmt::skip]
const FOG: &[&str] = &[
    "0dec87e3f4dc77a5", "5c79138e77a33090", "5dc3b25986622949", "6871d6e4b3ac9a10", "6f225b641c5b0708", "926c46bab3b86bd6",
    "9e27bded35fe7c33", "a10179ab7eda0dc3", "c7fd991b910dc7fe",
];

#[rustfmt::skip]
const HAZE: &[&str] = &[
    "0ae87df57872cddb", "1965252b040ab7a1", "2c2075d881142585", "2ec90dde3a54bd61", "6866a329e6c04b06", "731a39171b568298",
    "82d44f765c54eb89", "a9f81cb27f8acf70", "b2df6d3e752b4000",
];

#[rustfmt::skip]
const FLARE: &[&str] = &[
    "4273011b11446435",
];

#[rustfmt::skip]
const DOF: &[&str] = &[
    "291822a279c07067", "4786c6423491f17d", "f987c56098b9faff",
];

#[rustfmt::skip]
const PUDDLES: &[&str] = &[
    "009233e6fc2ea950", "00d4f202d66cb20d", "01a28a29760e6ff1", "01b5ba8f45e5157b", "020bb9a589623274", "02ba653899e251e2",
    "03b9421812394d00", "040447c949b2d153", "044867121988916d", "0451e4005b5fecc4", "0492441c1be87f0d", "059e1fb464dd1a74",
    "06f5033346b7fbb3", "073c18a12b6a65bc", "07795847b47a468d", "09a189955887f387", "0ae23eda8ad27070", "0e1f7df4c648e3e3",
    "0ecfabcc21fb4f25", "0f6126cd8a2b30fb", "10fbce8b21e7a83b", "1266f13876b9c91d", "1293089317f0b03e", "129f2731320921c5",
    "12c8f8b3f99d5dfb", "12dc5ca660598530", "149e9a1203ecddb3", "167a5cf53e9088a4", "172cf3799ea198a9", "17a5d68e4a6ca8bd",
    "17e1addbfb32c183", "17f05cc0a2ff4316", "1829d7e858609b85", "1865183bb28f0c4f", "1899eddced85499d", "18b47619333d3df9",
    "19ef37d28ab98445", "1b9423749e3f768e", "1dc45b6a30e423a7", "1e2adee812e8f66c", "1fabf017d2cbcee9", "20bc37d8a9fc70bc",
    "21a608476a88a4b9", "22ab45c14da04149", "235f08cfbeee1fd3", "240e96875c7a8617", "243758f8839125e3", "24ba88faecc22a76",
    "2673295165ce9a97", "269902fbf875d9f9", "269984ac64c980a5", "26b79fa5236d8269", "26d7113fd30aafb2", "278a8c5756ac89b2",
    "28d85d2493daf0b2", "2962af5ce83acfa5", "2d6e36db215210aa", "2dbcf83dbdc2708a", "2dee7141b2cba4df", "2df1f4ae89f3a94f",
    "2e543747108706a9", "2eb9182e927e23fd", "2ee6d2e5d1a16d5e", "2ef07e9b419b6aa2", "2fb6e3807ede2050", "2fd01fca16993001",
    "309dde3461e9f1fc", "34c321c09dd01d88", "365d4e65ed218f3f", "366063394f8cdcd0", "36abef60bdad5a05", "36ffca8349cc2bde",
    "37cbb6eb29dfa1a1", "389b5523f636414a", "3958faff0ab1e7cd", "3b2402d81b1a5d29", "3cf39428568aa956", "3db2ddfee2d63b0b",
    "3e7accafa26f2141", "407b445acabe4fac", "4238d96911fc816d", "43050e993e83e431", "4465d9ff5e2485dd", "463428a8f170a0cc",
    "4687027220f6666f", "473973fc7de2ffaf", "476932143752e240", "4787b160a7b495ca", "4817e05d5f356c8e", "490acdd60ff79bfd",
    "494498956841f3ae", "496fd7f3bd02b7d3", "4a445e6e8034229d", "4c9da0d36dda0bf3", "4cca129840948df8", "4e17a3956e15bb94",
    "4f5efb081ced314a", "4fb5de50f03a2c41", "505fb00df2fb0908", "50653eff1fb7b671", "52056fcf1c9dfd5c", "529268c8de6800bb",
    "52b76833c07edbd4", "53c3f2ffbcbd227f", "54dc4e7d714250c8", "587c9dabaafa3259", "58ba5393e4ae6e52", "5a33e90bf57cc62e",
    "5ab945f3f50d27a8", "5da9d4da6f1d8d12", "5dff3af2d8f8a06e", "5ed4ea7c618f8e82", "60445be36e22aaa5", "6095a4e2a1e6445c",
    "60ecaa381b3c9d9a", "61047f69eac04fa4", "612ac8dd504cd5d5", "6227ed697ccd4b95", "63cf060ac6e78c01", "66126023eabaeff1",
    "66448a71bb6037de", "667252bc2564e04b", "66a2926af58ef545", "670ed6a8ca56f7f1", "678ece2066210648", "67f14fd02d7f2c62",
    "681ca25dd5c368fc", "683793b454933361", "68d8bf9a72cd1b5a", "69e0f7fd6997898f", "6a1389f0a6a1ad7f", "6b316eb71d44571d",
    "6b6db9f1a526daeb", "6cc65b576b78c5a3", "6d1697b50fd19d1f", "6e9e6af077418e4b", "6ff901576d8267b4", "700b4454a7f5ad58",
    "74a2fba596663fff", "74eb9c9ea9df60f4", "751f3b5e292b7f9d", "789c2e20cdb32f43", "7933a53d52c6862f", "79428c4e9fb3bb01",
    "79848c219ac4e809", "7a4f80c0fe9054f1", "7ac9c71d3a2ed741", "7b23b00de0cc487a", "7c29df0d775934be", "7d0f14ce44746d7e",
    "7d96873b2b87fd59", "7ed9c69ad7079dfd", "7f52db5264c224df", "7fb1c042526c9386", "7fd1e4aa9b33c36c", "7ff86820e0ef2316",
    "82ad76bc8cde8f46", "8430487cd7199040", "8660e9822ebe4b62", "872658d8a9921bbe", "87908b5302393a78", "88169dacef79a267",
    "882d1cbcf57c49ea", "89dda95658f1a02a", "8db742fb765b98c1", "8ee3f9eded845325", "8f5c331cfc071478", "8fdc35651d2855d8",
    "906fe436e56a519b", "919b671c1bf1eb34", "94670f3cafb9f204", "94eb41dd5c3930e7", "969fb4f4c9bd1742", "96ab1d09bc35c110",
    "96af1da621d4c661", "98f63f7262c794cb", "9b0789d152eaf012", "9cd5f43a84ced6ea", "9d33c85e9bea59ff", "9e8afcd77e8d5ffb",
    "9ee0897b39bf48f4", "9f1d91b858afb572", "9f8f8dc7d2f193fb", "a0f76b2d4ec6e5ef", "a248649f07f1f4ff", "a258227be42d34fb",
    "a2c0981e48d77e91", "a32ed2b423087097", "a3628cb8a1bbf45e", "a5a111f6a30f4d22", "a5a3a8601b0349ef", "a61043a5f50de826",
    "a69d23f812750e53", "a6ad4cb790523b6f", "a9544ccdd0b433cd", "aa1d5df9cb552e93", "ab5a5d97107e2750", "ab8257fca2d39624",
    "abc6a80d46edc294", "ac3ee8590d949c0b", "acb44f0d708dff84", "acdeaf8a990612bd", "ad2f0725f72096ab", "b26a7617b4aa1c6e",
    "b4c469a7a0aa1117", "b4e8f969a31fbe0c", "b5170eb51bf622a8", "b5af1b92141d37bf", "b5ce21c28c05576a", "b660aff1022707e1",
    "b6b2c65237da725c", "b7126017b9945dbb", "b88dd115c7623b50", "b99b21da73f6267e", "bad2048f240f0db0", "bc36a833936e1604",
    "bd018ea93c00ddcd", "bd699afecf4b7b17", "bd79b6a06e2189ac", "bfdbf7f2a525d322", "c09d750938b360eb", "c18647c1c464c6b9",
    "c1b0dfbed94f6649", "c1e898e2ca39af60", "c26c6057c89c5bc9", "c3214bf70e3a5b66", "c43571e4824fff18", "c4587b5b956ed975",
    "c6b5b103893bdb03", "c6cfc9aca1e35cb5", "c8506b4739ed3873", "c8df7216c69cecbd", "ca01b95f23104c3c", "d10f30c1da46a4da",
    "d1da3cd0de7d0678", "d20f3c14f16535e0", "d2607b46410df0d8", "d28c5986a0c44dbf", "d3349e5ae538389f", "d70abcabd018addd",
    "d75f5e430419a483", "d7afc8737598aee7", "d8a45b328e276202", "d9df25d9d5b04921", "dbe05c1e82f10e1a", "dc668efe2afb66bb",
    "dcef9cb7cf6e0f88", "dcf5bc28e27ed9e9", "dd6d89219ec91b42", "ddcc59c5588e3d6d", "ddf1580a24479401", "ddfdd0f5b6ff80d1",
    "df4470eb25700153", "df4bbf14ee7d59dc", "e02264d6ea2ff36d", "e316cb3d5b722d53", "e36cecdeef5ab92b", "e3bdc7549ef0f683",
    "e42ff5b5ede47380", "e46a44b0855d7f74", "e5b2121a02f4f741", "e6385a9bdb60b1ad", "e6bc7adbe2d3542b", "e78f9f92060a5e4f",
    "e97a98a80a3e4658", "eadecf68519f666a", "eb2ebd397d7d80ad", "ed37e5f1a42b2514", "eeb9fba0521577ac", "efb3c02c3c4075c7",
    "f244300e4230e0d7", "f3cebb5e85527c4e", "f6917132ec1c3c5c", "f75dc79c7d524cf6", "fa3190675e879f4c", "fa8c85195f8a1e5f",
    "fed62e214818ab64", "ff26fbed941d127e",
];

pub(super) static GROUPS: [Group; 10] = [
    Group { var: "VICTORY_MENU_CLOUDS", hashes: CLOUDS },
    Group { var: "VICTORY_MENU_BLUR", hashes: BLUR },
    Group { var: "VICTORY_MENU_PARTICLES", hashes: PARTICLES },
    Group { var: "VICTORY_MENU_FOAM", hashes: FOAM },
    Group { var: "VICTORY_MENU_BLOOM", hashes: BLOOM },
    Group { var: "VICTORY_MENU_FOG", hashes: FOG },
    Group { var: "VICTORY_MENU_HAZE", hashes: HAZE },
    Group { var: "VICTORY_MENU_FLARE", hashes: FLARE },
    Group { var: "VICTORY_MENU_DOF", hashes: DOF },
    Group { var: "VICTORY_MENU_PUDDLES", hashes: PUDDLES },
];

/// Their places in [`GROUPS`].
pub(super) const CLOUDS_PASS: usize = 0;
pub(super) const BLUR_PASS: usize = 1;
pub(super) const PARTICLES_PASS: usize = 2;
pub(super) const FOAM_PASS: usize = 3;
pub(super) const BLOOM_PASS: usize = 4;
pub(super) const FOG_PASS: usize = 5;
pub(super) const HAZE_PASS: usize = 6;
pub(super) const FLARE_PASS: usize = 7;
pub(super) const DOF_PASS: usize = 8;
pub(super) const PUDDLES_PASS: usize = 9;

/// The group a shader is of, by its hash. (Asked for each draw while a pass
/// is left out: a look into a sorted list.)
pub(super) fn of(hash: &str) -> Option<usize> {
    static ALL: OnceLock<Vec<([u8; 16], u8)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut all: Vec<([u8; 16], u8)> = Vec::new();
        for (i, g) in GROUPS.iter().enumerate() {
            all.extend(g.hashes.iter().filter_map(|h| Some((h.as_bytes().try_into().ok()?, i as u8))));
        }
        all.sort_unstable();
        all
    });
    let key: [u8; 16] = hash.as_bytes().try_into().ok()?;
    let at = all.partition_point(|(h, _)| *h < key);
    all.get(at).filter(|(h, _)| *h == key).map(|(_, i)| usize::from(*i))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shader is found in a group of its own, sixteen digits each.
    #[test]
    fn shaders_are_found() {
        for g in &GROUPS {
            assert!(!g.hashes.is_empty() && g.var.starts_with("VICTORY_MENU_"));
            for h in g.hashes {
                assert!(h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()), "{h}");
                let found = of(h).unwrap();
                assert!(GROUPS[found].hashes.contains(h));
            }
        }
        assert_eq!(of("0000000000000000"), None);
        assert_eq!(of("short"), None);
    }
}
