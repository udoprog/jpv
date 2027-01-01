use web_sys::window;
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub(crate) struct Props {
    pub(crate) href: Option<AttrValue>,
    pub(crate) target: AttrValue,
    #[prop_or_default]
    pub(crate) title: Option<AttrValue>,
    #[prop_or_default]
    pub(crate) variant: sockel_yew023::ButtonVariant,
    #[prop_or_default]
    pub(crate) size: sockel_yew023::ButtonSize,
    #[prop_or_default]
    pub(crate) class: Classes,
    #[prop_or_default]
    pub(crate) icon: Option<Html>,
    /// The accessible name, for a button that is its icon alone.
    #[prop_or_default]
    pub(crate) label: Option<AttrValue>,
    #[prop_or_default]
    pub(crate) children: Html,
}

/// A button opening `href` in the named window, so the app stays open; with
/// no `href` it is disabled.
#[function_component]
pub(crate) fn ExternalButton(props: &Props) -> Html {
    let onclick = Callback::from({
        let href = props.href.clone();
        let target = props.target.clone();

        move |_: MouseEvent| {
            let (Some(href), Some(window)) = (&href, window()) else {
                return;
            };

            if let Err(error) = window.open_with_url_and_target(href, &target) {
                log::error!("Failed to open {href}: {error:?}");
            }
        }
    });

    html! {
        <sockel_yew023::Button variant={props.variant} size={props.size} class={props.class.clone()} tip={props.title.clone()}
            icon={props.icon.clone()} label={props.label.clone()} disabled={props.href.is_none()} {onclick}>
            {props.children.clone()}
        </sockel_yew023::Button>
    }
}
