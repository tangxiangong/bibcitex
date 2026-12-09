//! Non-activating floating `NSPanel` hosting a `WKWebView` for the compact citation picker.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSPanel, NSScreen, NSStatusWindowLevel, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

const PANEL_WIDTH: f64 = 640.0;
const PANEL_HEIGHT: f64 = 460.0;
const BRIDGE_NAME: &str = "bibcitex";

type ResignCallback = Box<dyn Fn() + 'static>;
type MessageCallback = Box<dyn Fn(String) + 'static>;

struct PanelIvars {
    on_resign: RefCell<Option<ResignCallback>>,
}

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PanelIvars]
    struct BibCiTeXPickerPanel;

    impl BibCiTeXPickerPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> Bool {
            Bool::YES
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> Bool {
            Bool::NO
        }

        #[unsafe(method(resignKeyWindow))]
        fn resign_key_window(&self) {
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
            if let Some(cb) = self.ivars().on_resign.borrow().as_ref() {
                cb();
            }
        }
    }
);

impl BibCiTeXPickerPanel {
    fn new(mtm: MainThreadMarker, rect: NSRect, on_resign: ResignCallback) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(PanelIvars {
            on_resign: RefCell::new(Some(on_resign)),
        });
        let style = NSWindowStyleMask::NonactivatingPanel | NSWindowStyleMask::Borderless;
        unsafe {
            msg_send![
                super(this),
                initWithContentRect: rect,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        }
    }
}

struct BridgeIvars {
    on_message: MessageCallback,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = BridgeIvars]
    struct WebViewBridgeHandler;

    impl WebViewBridgeHandler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive_script_message(
            &self,
            _controller: *mut AnyObject,
            message: *mut AnyObject,
        ) {
            if message.is_null() {
                return;
            }
            let body: *mut AnyObject = unsafe { msg_send![message, body] };
            if body.is_null() {
                return;
            }
            let ns_str: Option<Retained<NSString>> =
                unsafe { msg_send![body, description] };
            if let Some(text) = ns_str {
                (self.ivars().on_message)(text.to_string());
            }
        }
    }
);

impl WebViewBridgeHandler {
    fn new(mtm: MainThreadMarker, on_message: MessageCallback) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(BridgeIvars { on_message });
        unsafe { msg_send![super(this), init] }
    }
}

pub struct PickerPanel {
    panel: Retained<BibCiTeXPickerPanel>,
    webview: Retained<NSView>,
    _bridge_handler: Retained<WebViewBridgeHandler>,
    mtm: MainThreadMarker,
}

impl PickerPanel {
    pub fn new(
        mtm: MainThreadMarker,
        html: &str,
        on_message: impl Fn(String) + 'static,
        on_resign: impl Fn() + 'static,
    ) -> Result<Self, String> {
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(PANEL_WIDTH, PANEL_HEIGHT),
        );
        let panel = BibCiTeXPickerPanel::new(mtm, rect, Box::new(on_resign));

        panel.setLevel(NSStatusWindowLevel);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setMovableByWindowBackground(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient,
        );

        let bridge_handler = WebViewBridgeHandler::new(mtm, Box::new(on_message));
        let webview = create_webview(rect, &bridge_handler, html)?;

        if let Some(content_view) = panel.contentView() {
            content_view.setWantsLayer(true);
            content_view.addSubview(&webview);
        }

        Ok(Self {
            panel,
            webview,
            _bridge_handler: bridge_handler,
            mtm,
        })
    }

    pub fn show(&self) {
        self.position_on_active_screen();
        self.panel.orderFrontRegardless();
        self.panel.makeKeyWindow();
        let _ = self.panel.makeFirstResponder(Some(&self.webview));
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    pub fn push_json(&self, json: &str) {
        let script =
            format!("if (window.__bibcitexReceive) {{ window.__bibcitexReceive({json}); }}");
        let ns_script = NSString::from_str(&script);
        let nil_handler: *const AnyObject = std::ptr::null();
        let _: () = unsafe {
            msg_send![&*self.webview, evaluateJavaScript: &*ns_script, completionHandler: nil_handler]
        };
    }

    fn position_on_active_screen(&self) {
        let mouse = NSEvent::mouseLocation();
        let screens = NSScreen::screens(self.mtm);
        let mut target_frame = NSScreen::mainScreen(self.mtm)
            .map(|s| s.visibleFrame())
            .unwrap_or_else(|| NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)));

        for screen in screens.iter() {
            let frame = screen.frame();
            if mouse.x >= frame.origin.x
                && mouse.x <= frame.origin.x + frame.size.width
                && mouse.y >= frame.origin.y
                && mouse.y <= frame.origin.y + frame.size.height
            {
                target_frame = screen.visibleFrame();
                break;
            }
        }

        let x = target_frame.origin.x + (target_frame.size.width - PANEL_WIDTH) * 0.5;
        let y = target_frame.origin.y + (target_frame.size.height - PANEL_HEIGHT) * 0.68;
        self.panel
            .setFrameOrigin(NSPoint::new(x.round(), y.round()));
    }
}

fn create_webview(
    frame: NSRect,
    bridge_handler: &WebViewBridgeHandler,
    html: &str,
) -> Result<Retained<NSView>, String> {
    let config_cls =
        AnyClass::get(c"WKWebViewConfiguration").ok_or("WKWebViewConfiguration 不可用")?;
    let controller_cls =
        AnyClass::get(c"WKUserContentController").ok_or("WKUserContentController 不可用")?;
    let webview_cls = AnyClass::get(c"WKWebView").ok_or("WKWebView 不可用")?;

    unsafe {
        let config: Retained<AnyObject> = msg_send![config_cls, new];
        let controller: Retained<AnyObject> = msg_send![controller_cls, new];
        let name = NSString::from_str(BRIDGE_NAME);
        let _: () = msg_send![
            &*controller,
            addScriptMessageHandler: bridge_handler,
            name: &*name
        ];
        let _: () = msg_send![&*config, setUserContentController: &*controller];

        let alloc: *mut AnyObject = msg_send![webview_cls, alloc];
        let raw_webview: *mut NSView =
            msg_send![alloc, initWithFrame: frame, configuration: &*config];
        let webview = Retained::from_raw(raw_webview).ok_or("WKWebView 初始化失败")?;

        // Transparent background so the HTML card controls rounded corners and shadows cleanly.
        let draws_bg_key = NSString::from_str("drawsBackground");
        let ns_number_cls = AnyClass::get(c"NSNumber").ok_or("NSNumber 不可用")?;
        let no_num: Retained<AnyObject> = msg_send![ns_number_cls, numberWithBool: Bool::NO];
        let _: () = msg_send![&*webview, setValue: &*no_num, forKey: &*draws_bg_key];

        // Resize with panel content view.
        let autoresizing_mask: usize = (1 << 1) | (1 << 4); // NSViewWidthSizable | NSViewHeightSizable
        let _: () = msg_send![&*webview, setAutoresizingMask: autoresizing_mask];

        let ns_html = NSString::from_str(html);
        let nil_url: *const AnyObject = std::ptr::null();
        let _: *mut AnyObject = msg_send![&*webview, loadHTMLString: &*ns_html, baseURL: nil_url];

        Ok(webview)
    }
}
