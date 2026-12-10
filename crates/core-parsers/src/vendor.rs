use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Whether a format carries configuration or performance data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataDomain {
    Cm,
    Pm,
}

/// Supported (or planned) vendor dump formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VendorFormat {
    /// Detect the format by sniffing file names and content.
    #[default]
    Auto,
    /// Ericsson 3GPP BulkCM XML.
    EricssonBulkCm,
    /// Huawei CFGMML text exports.
    HuaweiCfgMml,
    /// Huawei GExport XML.
    HuaweiGExport,
    /// Nokia RAML XML.
    NokiaRaml,
    /// ZTE BulkCM / XLS exports.
    ZteCm,
    /// Ericsson CNAI v2 text exports.
    EricssonCnaiV2,
    /// 3GPP / multi-vendor `measCollec` PM XML.
    PmMeasCollec,
}

impl VendorFormat {
    /// Every concrete (non-`Auto`) format.
    pub const ALL: [VendorFormat; 7] = [
        VendorFormat::EricssonBulkCm,
        VendorFormat::HuaweiCfgMml,
        VendorFormat::HuaweiGExport,
        VendorFormat::NokiaRaml,
        VendorFormat::ZteCm,
        VendorFormat::EricssonCnaiV2,
        VendorFormat::PmMeasCollec,
    ];

    /// Stable machine identifier (matches the serde representation).
    pub fn id(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::EricssonBulkCm => "ericsson_bulk_cm",
            Self::HuaweiCfgMml => "huawei_cfg_mml",
            Self::HuaweiGExport => "huawei_g_export",
            Self::NokiaRaml => "nokia_raml",
            Self::ZteCm => "zte_cm",
            Self::EricssonCnaiV2 => "ericsson_cnai_v2",
            Self::PmMeasCollec => "pm_meas_collec",
        }
    }

    /// Human-friendly label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Auto => "Auto-detect",
            Self::EricssonBulkCm => "Ericsson BulkCM XML",
            Self::HuaweiCfgMml => "Huawei CFGMML",
            Self::HuaweiGExport => "Huawei GExport XML",
            Self::NokiaRaml => "Nokia RAML XML",
            Self::ZteCm => "ZTE BulkCM / XLS",
            Self::EricssonCnaiV2 => "Ericsson CNAIv2",
            Self::PmMeasCollec => "3GPP measCollec XML",
        }
    }

    /// Vendor name (`None` for `Auto` and multi-vendor formats).
    pub fn vendor(&self) -> Option<&'static str> {
        match self {
            Self::EricssonBulkCm | Self::EricssonCnaiV2 => Some("Ericsson"),
            Self::HuaweiCfgMml | Self::HuaweiGExport => Some("Huawei"),
            Self::NokiaRaml => Some("Nokia"),
            Self::ZteCm => Some("ZTE"),
            Self::Auto | Self::PmMeasCollec => None,
        }
    }

    /// CM or PM domain (`None` for `Auto`).
    pub fn domain(&self) -> Option<DataDomain> {
        match self {
            Self::Auto => None,
            Self::PmMeasCollec => Some(DataDomain::Pm),
            _ => Some(DataDomain::Cm),
        }
    }

    /// Best-effort content sniffing from the first bytes of a (decompressed) file.
    ///
    /// Returns `None` when nothing matches; real parsers may refine this further.
    pub fn sniff(head: &[u8]) -> Option<VendorFormat> {
        let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
        let text = String::from_utf8_lossy(&head[..head.len().min(16 * 1024)]);
        let lower = text.to_ascii_lowercase();
        let is_xml = lower.trim_start().starts_with('<');
        if lower.contains("<meascollecfile")
            || (lower.contains("measdata") && lower.contains("measinfo"))
        {
            Some(Self::PmMeasCollec)
        } else if lower.contains("<raml")
            || lower.contains("raml20.xsd")
            || lower.contains("raml21.xsd")
        {
            Some(Self::NokiaRaml)
        } else if lower.contains("<spec:syndata")
            || (lower.contains("<class name=") && lower.contains("<object"))
        {
            Some(Self::HuaweiGExport)
        } else if is_xml
            && (lower.contains("<mo classname=")
                || lower.contains("<moi ")
                || lower.contains("<melocaldn")
                || (lower.contains("<objecttype") && lower.contains("<fieldname")))
        {
            Some(Self::ZteCm)
        } else if lower.contains("<bulkcmconfigdatafile")
            || lower.contains("configdata.xsd")
            || lower.contains("<xn:subnetwork")
            || lower.contains("<xn:mecontext")
        {
            if lower.contains("zte") {
                Some(Self::ZteCm)
            } else {
                Some(Self::EricssonBulkCm)
            }
        } else if !is_xml
            && text.lines().any(|l| {
                let t = l.trim_start();
                [
                    "ADD ", "SET ", "MOD ", "ACT ", "DEA ", "BLK ", "UBL ", "UIN ",
                ]
                .iter()
                .any(|v| t.starts_with(v))
                    && t.contains(':')
                    && (t.trim_end().ends_with(';') || t.contains('='))
            })
        {
            Some(Self::HuaweiCfgMml)
        } else if !is_xml
            && (lower.contains(".set ")
                || lower.trim_start().starts_with("subnetwork,")
                || lower
                    .lines()
                    .any(|l| l.starts_with(".domain ") || l.starts_with(".subnetwork ")))
        {
            Some(Self::EricssonCnaiV2)
        } else {
            None
        }
    }
}

impl fmt::Display for VendorFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for VendorFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let norm: String = s
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        let found = match norm.as_str() {
            "auto" => Self::Auto,
            "ericssonbulkcm" | "bulkcm" | "ericsson" => Self::EricssonBulkCm,
            "huaweicfgmml" | "cfgmml" | "mml" => Self::HuaweiCfgMml,
            "huaweigexport" | "gexport" => Self::HuaweiGExport,
            "nokiaraml" | "raml" | "nokia" => Self::NokiaRaml,
            "ztecm" | "zte" => Self::ZteCm,
            "ericssoncnaiv2" | "cnaiv2" | "cnai" => Self::EricssonCnaiV2,
            "pmmeascollec" | "meascollec" | "pm" => Self::PmMeasCollec,
            _ => return Err(format!("unknown vendor format '{s}'")),
        };
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_from_str() {
        for f in VendorFormat::ALL {
            assert_eq!(f.id().parse::<VendorFormat>().unwrap(), f);
        }
        assert_eq!("auto".parse::<VendorFormat>().unwrap(), VendorFormat::Auto);
        assert!("nope".parse::<VendorFormat>().is_err());
    }

    #[test]
    fn serde_matches_id() {
        for f in VendorFormat::ALL {
            let json = serde_json::to_string(&f).unwrap();
            assert_eq!(json, format!("\"{}\"", f.id()));
        }
    }

    #[test]
    fn sniff_basic_formats() {
        assert_eq!(
            VendorFormat::sniff(b"<?xml version=\"1.0\"?><measCollecFile xmlns=\"x\">"),
            Some(VendorFormat::PmMeasCollec)
        );
        assert_eq!(
            VendorFormat::sniff(b"<?xml?><raml version=\"2.0\">"),
            Some(VendorFormat::NokiaRaml)
        );
        assert_eq!(
            VendorFormat::sniff(b"<bulkCmConfigDataFile xmlns=\"configData.xsd\">"),
            Some(VendorFormat::EricssonBulkCm)
        );
        assert_eq!(
            VendorFormat::sniff(b"//header\nADD CELL:LOCALCELLID=1,CELLNAME=\"A\";\n"),
            Some(VendorFormat::HuaweiCfgMml)
        );
        assert_eq!(VendorFormat::sniff(b"hello world"), None);
        assert_eq!(
            VendorFormat::sniff(b"<bulkCmConfigDataFile><configData><class name=\"X\"><object/>"),
            Some(VendorFormat::HuaweiGExport)
        );
        assert_eq!(
            VendorFormat::sniff(b".domain RNW\n.set bsc B1\n"),
            Some(VendorFormat::EricssonCnaiV2)
        );
        assert_eq!(
            VendorFormat::sniff(b"<DataFile><ObjectType>X</ObjectType><FieldName>"),
            Some(VendorFormat::ZteCm)
        );
    }
}
