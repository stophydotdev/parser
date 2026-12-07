use super::ExtractError;
use super::xml::{Tag, truthy, walk};
use crate::formats::ooxml::{Xml, attr};

pub(super) struct Workbook {
    pub sheets: Vec<Sheet>,
    pub date1904: bool,
}

pub(super) struct Sheet {
    pub name: String,
    pub relationship: String,
    pub visible: bool,
}

pub(super) fn read(xml: &mut Xml<'_, '_>) -> Result<Workbook, ExtractError> {
    let mut workbook = Workbook {
        sheets: Vec::new(),
        date1904: false,
    };
    walk(xml, |tag| {
        let Tag::Open(element) = tag else {
            return;
        };
        match element.local_name().as_ref() {
            "workbookPr" => {
                workbook.date1904 = attr(element, "date1904").is_some_and(|value| truthy(&value));
            }
            "sheet" => {
                if let (Some(name), Some(relationship)) =
                    (attr(element, "name"), attr(element, "id"))
                {
                    workbook.sheets.push(Sheet {
                        name: name.into_owned(),
                        relationship: relationship.into_owned(),
                        visible: attr(element, "state").is_none_or(|state| state == "visible"),
                    });
                }
            }
            _ => {}
        }
    })?;
    Ok(workbook)
}
