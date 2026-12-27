//! Fase 6: runtime JavaScript do Gecko (Boa) + bindings DOM.
//!
//! Expõe `window`, `document`, `console`, `setTimeout`, `Promise` (job queue)
//! e `Element` (`tagName`, `textContent`, `id`, `className`, `classList`,
//! `getAttribute`, `setAttribute`, `appendChild`, `removeChild`,
//! `querySelector`, `querySelectorAll`, `addEventListener`).
//! O `Dom` é partilhado com o Rust por `Rc<RefCell<Dom>>`, para que alterações
//! feitas por JS afetem o Reflow.
//!
//! Compatível com boa_engine 0.22 (`Context` sem lifetime, `NativeFunction`,
//! `JsArgs`, `JsObject::set`, `define_property_or_throw`, `JsObject::with_object_proto`).

#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use boa_engine::context::Context;
use boa_engine::native_function::NativeFunction;
use boa_engine::object::JsObject;
use boa_engine::object::builtins::JsArray;
use boa_engine::property::PropertyDescriptor;
use boa_engine::{JsArgs, JsValue, Source, js_string};

use crate::dom::{Dom, NodeId, NodeKind};
use crate::net::NetworkLoader;

type DomRef = Rc<RefCell<Dom>>;
type ListenersRef = Rc<RefCell<Vec<(String, NodeId, JsObject)>>>;
type TimersRef = Rc<RefCell<Vec<Option<JsObject>>>>;
type ConsoleRef = Rc<RefCell<Vec<String>>>;
type LoaderRef = Rc<RefCell<NetworkLoader>>;
type StorageRef = Rc<RefCell<HashMap<String, String>>>;

fn js_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn promise_from_source(context: &mut Context, code: &str) -> JsValue {
    match context.eval(Source::from_bytes(code.as_bytes())) {
        Ok(v) => v,
        Err(_) => JsValue::undefined(),
    }
}

fn make_storage(context: &mut Context, data: &StorageRef) -> JsObject {
    let obj = JsObject::with_object_proto(context.realm().intrinsics());
    let get_item = data.clone();
    let f = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let key = arg_string(args, 0, ctx);
            Ok(match get_item.borrow().get(&key) {
                Some(v) => js_str_value(v),
                None => JsValue::null(),
            })
        })
    };
    let _ = obj.set(
        js_string!("getItem"),
        JsValue::from(f.to_js_function(context.realm())),
        false,
        context,
    );
    let set_item = data.clone();
    let f = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            set_item
                .borrow_mut()
                .insert(arg_string(args, 0, ctx), arg_string(args, 1, ctx));
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("setItem"),
        JsValue::from(f.to_js_function(context.realm())),
        false,
        context,
    );
    let rm = data.clone();
    let f = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            rm.borrow_mut().remove(&arg_string(args, 0, ctx));
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("removeItem"),
        JsValue::from(f.to_js_function(context.realm())),
        false,
        context,
    );
    let clr = data.clone();
    let f = unsafe {
        NativeFunction::from_closure(move |_this, _args, _ctx| {
            clr.borrow_mut().clear();
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("clear"),
        JsValue::from(f.to_js_function(context.realm())),
        false,
        context,
    );
    let key_data = data.clone();
    let g = unsafe {
        NativeFunction::from_closure(move |_this, _args, _ctx| {
            Ok(JsValue::from(key_data.borrow().len() as f64))
        })
    };
    let noop =
        unsafe { NativeFunction::from_closure(move |_this, _args, _ctx| Ok(JsValue::undefined())) };
    define_accessor(&obj, "length", g, noop, context);
    obj
}

#[derive(Clone)]
struct XhrRequest {
    method: String,
    url: String,
    ready: u16,
    response: String,
    listeners: Vec<(String, JsObject)>,
}

impl XhrRequest {
    fn new() -> Self {
        Self {
            method: String::new(),
            url: String::new(),
            ready: 0,
            response: String::new(),
            listeners: Vec::new(),
        }
    }
}

fn make_xhr(context: &mut Context, loader: &LoaderRef) -> JsObject {
    let obj = JsObject::with_object_proto(context.realm().intrinsics());
    let state: Rc<RefCell<XhrRequest>> = Rc::new(RefCell::new(XhrRequest::new()));
    let ready_accessor_state = state.clone();
    let g = unsafe {
        NativeFunction::from_closure(move |_this, _args, _ctx| {
            Ok(JsValue::from(
                if ready_accessor_state.borrow().response.is_empty() {
                    0.0
                } else {
                    4.0
                },
            ))
        })
    };
    let noop =
        unsafe { NativeFunction::from_closure(move |_this, _args, _ctx| Ok(JsValue::undefined())) };
    define_accessor(&obj, "readyState", g, noop, context);

    for prop in ["status", "responseText", "response"] {
        let st = state.clone();
        let g = unsafe {
            NativeFunction::from_closure(move |_this, _args, _ctx| {
                let s = st.borrow();
                match prop {
                    "status" => Ok(JsValue::from(s.ready as f64)),
                    _ => Ok(js_str_value(&s.response)),
                }
            })
        };
        let noop = unsafe {
            NativeFunction::from_closure(move |_this, _args, _ctx| Ok(JsValue::undefined()))
        };
        define_accessor(&obj, prop, g, noop, context);
    }

    let open_state = state.clone();
    let open = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let mut s = open_state.borrow_mut();
            s.method = arg_string(args, 0, ctx).to_ascii_uppercase();
            s.url = arg_string(args, 1, ctx);
            s.ready = 0;
            s.response.clear();
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("open"),
        JsValue::from(open.to_js_function(context.realm())),
        false,
        context,
    );

    let add_state = state.clone();
    let add = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let kind = arg_string(args, 0, ctx);
            if let Some(cb) = args.get_or_undefined(1).as_object() {
                add_state.borrow_mut().listeners.push((kind, cb.clone()));
            }
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("addEventListener"),
        JsValue::from(add.to_js_function(context.realm())),
        false,
        context,
    );

    let send_state = state.clone();
    let send_loader = loader.clone();
    let send = unsafe {
        NativeFunction::from_closure(move |_this, _args, ctx| {
            let (url, callbacks) = {
                let mut s = send_state.borrow_mut();
                s.response.clear();
                (s.url.clone(), s.listeners.clone())
            };
            let result = send_loader.borrow().fetch(&url);
            let event = JsObject::with_object_proto(ctx.realm().intrinsics());
            match result {
                Ok(res) => {
                    send_state.borrow_mut().ready = res.status;
                    send_state.borrow_mut().response = res.text();
                }
                Err(e) => {
                    send_state.borrow_mut().ready = 0;
                    send_state.borrow_mut().response = e;
                }
            }
            for (_kind, cb) in callbacks {
                let _ = cb.call(&JsValue::undefined(), &[JsValue::from(event.clone())], ctx);
            }
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("send"),
        JsValue::from(send.to_js_function(context.realm())),
        false,
        context,
    );

    obj
}

const NODE_ID_PROP: &str = "__geckoNodeId";

fn js_str_value(s: &str) -> JsValue {
    JsValue::from(js_string!(s))
}

fn arg_string(args: &[JsValue], idx: usize, ctx: &mut Context) -> String {
    args.get_or_undefined(idx)
        .to_string(ctx)
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default()
}

fn node_id_of(obj: &JsObject, ctx: &mut Context) -> Option<NodeId> {
    let v = obj.get(js_string!(NODE_ID_PROP), ctx).ok()?;
    let n = v.as_number()?;
    if n.is_finite() && n >= 0.0 {
        Some(n as usize)
    } else {
        None
    }
}

fn define_accessor(
    obj: &JsObject,
    name: &str,
    getter: NativeFunction,
    setter: NativeFunction,
    context: &mut Context,
) {
    let desc = PropertyDescriptor::builder()
        .get(getter.to_js_function(context.realm()))
        .set(setter.to_js_function(context.realm()))
        .enumerable(true)
        .configurable(true)
        .build();
    let _ = obj.define_property_or_throw(js_string!(name), desc, context);
}

fn title_text(dom: &Dom) -> String {
    let Some(title) = dom.query_selector("title") else {
        return String::new();
    };
    dom.children(title)
        .first()
        .and_then(|&c| match dom.kind(c) {
            NodeKind::Text(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn text_content(dom: &Dom, id: NodeId) -> String {
    match dom.kind(id) {
        NodeKind::Text(t) => t.clone(),
        _ => dom
            .children(id)
            .iter()
            .filter_map(|&c| match dom.kind(c) {
                NodeKind::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Constrói o objeto JS de um nó DOM, com `tagName`, propriedades e métodos.
fn make_element(
    context: &mut Context,
    dom: &DomRef,
    listeners: &ListenersRef,
    id: NodeId,
) -> JsObject {
    let obj = JsObject::with_object_proto(context.realm().intrinsics());
    let tag = match dom.borrow().kind(id) {
        NodeKind::Element { tag, .. } => tag.clone(),
        _ => "#text".to_string(),
    };
    let _ = obj.set(
        js_string!(NODE_ID_PROP),
        JsValue::from(id as f64),
        false,
        context,
    );
    let _ = obj.set(
        js_string!("tagName"),
        js_str_value(&tag.to_uppercase()),
        false,
        context,
    );
    let _ = obj.set(
        js_string!("nodeType"),
        JsValue::from(
            if matches!(dom.borrow().kind(id), NodeKind::Element { .. }) {
                1
            } else {
                3
            },
        ),
        false,
        context,
    );

    // textContent (getter/setter ligado ao DOM)
    let dom_get = dom.clone();
    let getter = unsafe {
        NativeFunction::from_closure(move |_this, _args, _ctx| {
            Ok(js_str_value(&text_content(&dom_get.borrow(), id)))
        })
    };
    let dom_set = dom.clone();
    let setter = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let value = arg_string(args, 0, ctx);
            dom_set.borrow_mut().set_text_content(id, value);
            Ok(JsValue::undefined())
        })
    };
    define_accessor(&obj, "textContent", getter, setter, context);

    // id / className (espelham atributos)
    for (prop, attr) in [("id", "id"), ("className", "class")] {
        let dom_get = dom.clone();
        let g = unsafe {
            NativeFunction::from_closure(move |_this, _args, _ctx| {
                let val = dom_get
                    .borrow()
                    .attrs(id)
                    .and_then(|a| a.get(attr))
                    .cloned()
                    .unwrap_or_default();
                Ok(js_str_value(&val))
            })
        };
        let dom_set = dom.clone();
        let attr_owned = attr.to_string();
        let s = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let value = arg_string(args, 0, ctx);
                dom_set.borrow_mut().set_attr(id, attr_owned.clone(), value);
                Ok(JsValue::undefined())
            })
        };
        define_accessor(&obj, prop, g, s, context);
    }

    // classList: add / remove / contains / toggle
    let cl = JsObject::with_object_proto(context.realm().intrinsics());
    let dom_cl = dom.clone();
    let cl_add = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let mut d = dom_cl.borrow_mut();
            let mut list = d
                .attrs(id)
                .and_then(|a| a.get("class"))
                .cloned()
                .unwrap_or_default();
            for i in 0..args.len() {
                let c = arg_string(args, i, ctx);
                if !list.split_whitespace().any(|x| x == c) {
                    if !list.is_empty() {
                        list.push(' ');
                    }
                    list.push_str(&c);
                }
            }
            d.set_attr(id, "class".into(), list);
            Ok(JsValue::undefined())
        })
    };
    let _ = cl.set(
        js_string!("add"),
        JsValue::from(cl_add.to_js_function(context.realm())),
        false,
        context,
    );
    let dom_cl = dom.clone();
    let cl_remove = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let mut d = dom_cl.borrow_mut();
            let list = d
                .attrs(id)
                .and_then(|a| a.get("class"))
                .cloned()
                .unwrap_or_default();
            let mut keep: Vec<String> = list
                .split_whitespace()
                .map(String::from)
                .filter(|c| {
                    (0..args.len()).all(|i| {
                        let r = args
                            .get_or_undefined(i)
                            .to_string(ctx)
                            .map(|s| s.to_std_string_escaped())
                            .unwrap_or_default();
                        r != *c
                    })
                })
                .collect();
            keep.dedup();
            d.set_attr(id, "class".into(), keep.join(" "));
            Ok(JsValue::undefined())
        })
    };
    let _ = cl.set(
        js_string!("remove"),
        JsValue::from(cl_remove.to_js_function(context.realm())),
        false,
        context,
    );
    let dom_cl = dom.clone();
    let cl_contains = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let c = arg_string(args, 0, ctx);
            let has = dom_cl
                .borrow()
                .attrs(id)
                .and_then(|a| a.get("class"))
                .is_some_and(|list| list.split_whitespace().any(|x| x == c));
            Ok(JsValue::from(has))
        })
    };
    let _ = cl.set(
        js_string!("contains"),
        JsValue::from(cl_contains.to_js_function(context.realm())),
        false,
        context,
    );
    let _ = obj.set(js_string!("classList"), JsValue::from(cl), false, context);

    // getAttribute / setAttribute / removeAttribute
    let dom_get = dom.clone();
    let get_attr = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let name = arg_string(args, 0, ctx);
            let val = dom_get
                .borrow()
                .attrs(id)
                .and_then(|a| a.get(&name))
                .cloned();
            Ok(match val {
                Some(v) => js_str_value(&v),
                None => JsValue::null(),
            })
        })
    };
    let _ = obj.set(
        js_string!("getAttribute"),
        JsValue::from(get_attr.to_js_function(context.realm())),
        false,
        context,
    );
    let dom_set = dom.clone();
    let set_attr = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let name = arg_string(args, 0, ctx);
            let value = arg_string(args, 1, ctx);
            dom_set.borrow_mut().set_attr(id, name, value);
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("setAttribute"),
        JsValue::from(set_attr.to_js_function(context.realm())),
        false,
        context,
    );
    let dom_rm = dom.clone();
    let rm_attr = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let name = arg_string(args, 0, ctx);
            dom_rm.borrow_mut().remove_attr(id, &name);
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("removeAttribute"),
        JsValue::from(rm_attr.to_js_function(context.realm())),
        false,
        context,
    );

    // appendChild / removeChild
    let dom_clone = dom.clone();
    let list_clone = listeners.clone();
    let append = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let Some(child_obj) = args.get_or_undefined(0).as_object() else {
                return Ok(JsValue::null());
            };
            let Some(child) = node_id_of(&child_obj, ctx) else {
                return Ok(args.get_or_undefined(0).clone());
            };
            {
                let mut d = dom_clone.borrow_mut();
                if d.parent(child).is_some() {
                    return Ok(JsValue::from(child_obj));
                }
                d.append_child(id, child);
            }
            Ok(JsValue::from(make_element(
                ctx,
                &dom_clone,
                &list_clone,
                child,
            )))
        })
    };
    let _ = obj.set(
        js_string!("appendChild"),
        JsValue::from(append.to_js_function(context.realm())),
        false,
        context,
    );
    let dom_clone = dom.clone();
    let remove = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let Some(child_obj) = args.get_or_undefined(0).as_object() else {
                return Ok(JsValue::null());
            };
            if let Some(child) = node_id_of(&child_obj, ctx) {
                dom_clone.borrow_mut().remove_child(id, child);
            }
            Ok(args.get_or_undefined(0).clone())
        })
    };
    let _ = obj.set(
        js_string!("removeChild"),
        JsValue::from(remove.to_js_function(context.realm())),
        false,
        context,
    );

    // addEventListener
    let list = listeners.clone();
    let add = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let kind = arg_string(args, 0, ctx);
            if let Some(func) = args.get_or_undefined(1).as_object() {
                list.borrow_mut().push((kind, id, func.clone()));
            }
            Ok(JsValue::undefined())
        })
    };
    let _ = obj.set(
        js_string!("addEventListener"),
        JsValue::from(add.to_js_function(context.realm())),
        false,
        context,
    );

    obj
}

pub struct JsRuntime {
    context: Context,
    dom: DomRef,
    listeners: ListenersRef,
    timers: TimersRef,
    console: ConsoleRef,
}

impl JsRuntime {
    pub fn new(dom: Dom) -> Self {
        let dom = Rc::new(RefCell::new(dom));
        let listeners = Rc::new(RefCell::new(Vec::new()));
        let timers: TimersRef = Rc::new(RefCell::new(Vec::new()));
        let console: ConsoleRef = Rc::new(RefCell::new(Vec::new()));
        let mut context = Context::default();

        // window aponta para o próprio objeto global.
        let global = context.global_object().clone();
        let _ = context.global_object().set(
            js_string!("window"),
            JsValue::from(global.clone()),
            false,
            &mut context,
        );

        // console.log / warn / error
        let console_obj = JsObject::with_object_proto(context.realm().intrinsics());
        for method in ["log", "warn", "error"] {
            let sink = console.clone();
            let m = method.to_string();
            let f = unsafe {
                NativeFunction::from_closure(move |_this, args, ctx| {
                    let line = (0..args.len())
                        .map(|i| arg_string(args, i, ctx))
                        .collect::<Vec<_>>()
                        .join(" ");
                    sink.borrow_mut().push(format!("[{m}] {line}"));
                    Ok(JsValue::undefined())
                })
            };
            let _ = console_obj.set(
                js_string!(method),
                JsValue::from(f.to_js_function(context.realm())),
                false,
                &mut context,
            );
        }
        let _ = global.set(
            js_string!("console"),
            JsValue::from(console_obj),
            false,
            &mut context,
        );

        // Rede: fetch() e XMLHttpRequest sobre NetworkLoader
        let loader: LoaderRef = Rc::new(RefCell::new(NetworkLoader::new()));
        let fetch_loader = loader.clone();
        let fetch_fn = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let url = arg_string(args, 0, ctx);
                match fetch_loader.borrow().fetch(&url) {
                    Ok(res) => {
                        let body = res.text();
                        let resp = JsObject::with_object_proto(ctx.realm().intrinsics());
                        let _ = resp.set(
                            js_string!("ok"),
                            JsValue::from((200..300).contains(&(res.status))),
                            false,
                            ctx,
                        );
                        let _ = resp.set(
                            js_string!("status"),
                            JsValue::from(res.status as f64),
                            false,
                            ctx,
                        );
                        let _ = resp.set(js_string!("url"), js_str_value(&res.url), false, ctx);
                        let body_lit = js_quote(&body);
                        let body_lit_for_text = body_lit.clone();
                        let text = NativeFunction::from_closure(move |_this, _args, ctx| {
                            let code = format!("Promise.resolve({})", body_lit_for_text);
                            Ok(promise_from_source(ctx, &code))
                        });
                        let _ = resp.set(
                            js_string!("text"),
                            JsValue::from(text.to_js_function(ctx.realm())),
                            false,
                            ctx,
                        );
                        let json = NativeFunction::from_closure(move |_this, _args, ctx| {
                            let code = format!("Promise.resolve(JSON.parse({}))", body_lit.clone());
                            Ok(promise_from_source(ctx, &code))
                        });
                        let _ = resp.set(
                            js_string!("json"),
                            JsValue::from(json.to_js_function(ctx.realm())),
                            false,
                            ctx,
                        );
                        let _ = ctx.global_object().set(
                            js_string!("__geckoFetchResponse"),
                            JsValue::from(resp),
                            false,
                            ctx,
                        );
                        let code = "Promise.resolve(__geckoFetchResponse)".to_string();
                        Ok(promise_from_source(ctx, &code))
                    }
                    Err(e) => {
                        let code = format!("Promise.reject({})", js_quote(&e));
                        Ok(promise_from_source(ctx, &code))
                    }
                }
            })
        };
        let _ = global.set(
            js_string!("fetch"),
            JsValue::from(fetch_fn.to_js_function(context.realm())),
            false,
            &mut context,
        );
        let xhr_loader = loader.clone();
        let xhr_ctor = unsafe {
            NativeFunction::from_closure(move |_this, _args, ctx| {
                Ok(JsValue::from(make_xhr(ctx, &xhr_loader)))
            })
        };
        let _ = global.set(
            js_string!("XMLHttpRequest"),
            JsValue::from(xhr_ctor.to_js_function(context.realm())),
            false,
            &mut context,
        );

        // localStorage / sessionStorage
        let local_data: StorageRef = Rc::new(RefCell::new(HashMap::new()));
        let session_data: StorageRef = Rc::new(RefCell::new(HashMap::new()));
        let local_obj = make_storage(&mut context, &local_data);
        let session_obj = make_storage(&mut context, &session_data);
        let _ = global.set(
            js_string!("localStorage"),
            JsValue::from(local_obj),
            false,
            &mut context,
        );
        let _ = global.set(
            js_string!("sessionStorage"),
            JsValue::from(session_obj),
            false,
            &mut context,
        );

        // setTimeout(fn, delay, ...args) / clearTimeout(id)
        let timers_set = timers.clone();
        let set_timeout = unsafe {
            NativeFunction::from_closure(move |_this, args, _ctx| {
                if let Some(cb) = args.get_or_undefined(0).as_object() {
                    let mut list = timers_set.borrow_mut();
                    list.push(Some(cb.clone()));
                    Ok(JsValue::from(list.len() as f64))
                } else {
                    Ok(JsValue::from(0.0))
                }
            })
        };
        let _ = global.set(
            js_string!("setTimeout"),
            JsValue::from(set_timeout.to_js_function(context.realm())),
            false,
            &mut context,
        );
        let timers_clear = timers.clone();
        let clear_timeout = unsafe {
            NativeFunction::from_closure(move |_this, args, _ctx| {
                if let Some(id) = args.get_or_undefined(0).as_number() {
                    let idx = (id as usize).saturating_sub(1);
                    let mut list = timers_clear.borrow_mut();
                    if idx < list.len() {
                        list[idx] = None;
                    }
                }
                Ok(JsValue::undefined())
            })
        };
        let _ = global.set(
            js_string!("clearTimeout"),
            JsValue::from(clear_timeout.to_js_function(context.realm())),
            false,
            &mut context,
        );

        //Funções auxiliares de criação de nós
        let dom_create = dom.clone();
        let list_create = listeners.clone();
        let create_element = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let tag = arg_string(args, 0, ctx);
                if tag.is_empty() {
                    return Ok(JsValue::null());
                }
                let id = dom_create.borrow_mut().create_element(&tag);
                Ok(JsValue::from(make_element(
                    ctx,
                    &dom_create,
                    &list_create,
                    id,
                )))
            })
        };
        let dom_ct = dom.clone();
        let list_ct = listeners.clone();
        let create_text = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let text = arg_string(args, 0, ctx);
                let id = dom_ct.borrow_mut().create_text(&text);
                Ok(JsValue::from(make_element(ctx, &dom_ct, &list_ct, id)))
            })
        };

        // document.querySelector / querySelectorAll / getElementById
        let dom_q = dom.clone();
        let list_q = listeners.clone();
        let query = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let selector = arg_string(args, 0, ctx);
                match dom_q.borrow().query_selector(&selector) {
                    Some(id) => Ok(JsValue::from(make_element(ctx, &dom_q, &list_q, id))),
                    None => Ok(JsValue::null()),
                }
            })
        };
        let dom_qa = dom.clone();
        let list_qa = listeners.clone();
        let query_all = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let selector = arg_string(args, 0, ctx);
                let ids = dom_qa.borrow().query_selector_all(&selector);
                let arr = JsArray::new(ctx).unwrap_or_else(|_| unreachable!());
                for id in ids {
                    let _ = arr.push(JsValue::from(make_element(ctx, &dom_qa, &list_qa, id)), ctx);
                }
                Ok(JsValue::from(arr))
            })
        };
        let dom_id = dom.clone();
        let list_id = listeners.clone();
        let by_id = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let ident = arg_string(args, 0, ctx);
                match dom_id.borrow().query_selector(&format!("#{ident}")) {
                    Some(id) => Ok(JsValue::from(make_element(ctx, &dom_id, &list_id, id))),
                    None => Ok(JsValue::null()),
                }
            })
        };

        let doc = JsObject::with_object_proto(context.realm().intrinsics());
        let _ = doc.set(
            js_string!("createElement"),
            JsValue::from(create_element.to_js_function(context.realm())),
            false,
            &mut context,
        );
        let _ = doc.set(
            js_string!("createTextNode"),
            JsValue::from(create_text.to_js_function(context.realm())),
            false,
            &mut context,
        );
        let _ = doc.set(
            js_string!("querySelector"),
            JsValue::from(query.to_js_function(context.realm())),
            false,
            &mut context,
        );
        let _ = doc.set(
            js_string!("querySelectorAll"),
            JsValue::from(query_all.to_js_function(context.realm())),
            false,
            &mut context,
        );
        let _ = doc.set(
            js_string!("getElementById"),
            JsValue::from(by_id.to_js_function(context.realm())),
            false,
            &mut context,
        );

        // document.title / document.body / document.head
        let dom_tg = dom.clone();
        let get_title = unsafe {
            NativeFunction::from_closure(move |_this, _args, _ctx| {
                Ok(js_str_value(&title_text(&dom_tg.borrow())))
            })
        };
        let dom_ts = dom.clone();
        let set_title = unsafe {
            NativeFunction::from_closure(move |_this, args, ctx| {
                let value = arg_string(args, 0, ctx);
                dom_ts.borrow_mut().set_title_text(value);
                Ok(JsValue::undefined())
            })
        };
        define_accessor(&doc, "title", get_title, set_title, &mut context);

        for tag in ["body", "head"] {
            let dom_el = dom.clone();
            let list_el = listeners.clone();
            let t = tag.to_string();
            let g = unsafe {
                NativeFunction::from_closure(move |_this, _args, ctx| {
                    match dom_el.borrow().query_selector(&t) {
                        Some(id) => Ok(JsValue::from(make_element(ctx, &dom_el, &list_el, id))),
                        None => Ok(JsValue::null()),
                    }
                })
            };
            let noop = unsafe {
                NativeFunction::from_closure(move |_this, _args, _ctx| Ok(JsValue::undefined()))
            };
            define_accessor(&doc, tag, g, noop, &mut context);
        }

        let _ = global.set(
            js_string!("document"),
            JsValue::from(doc),
            false,
            &mut context,
        );

        Self {
            context,
            dom,
            listeners,
            timers,
            console,
        }
    }

    pub fn dom(&self) -> DomRef {
        self.dom.clone()
    }

    pub fn console_messages(&self) -> Vec<String> {
        self.console.borrow().clone()
    }

    /// Executa código JavaScript e drena a fila de microtasks (Promises).
    pub fn execute(&mut self, code: &str) -> Result<String, String> {
        let value = self
            .context
            .eval(Source::from_bytes(code))
            .map_err(|e| format!("JS: {e}"))?;
        let _ = self.context.run_jobs();
        value
            .to_string(&mut self.context)
            .map(|s| s.to_std_string_escaped())
            .map_err(|e| format!("JS: {e}"))
    }

    /// Executa os callbacks registados por `setTimeout` e drena microtasks.
    pub fn run_timers(&mut self) -> usize {
        let pending = std::mem::take(&mut *self.timers.borrow_mut());
        let count = pending.iter().filter(|cb| cb.is_some()).count();
        for cb in pending.into_iter().flatten() {
            let _ = cb.call(&JsValue::undefined(), &[], &mut self.context);
            let _ = self.context.run_jobs();
        }
        count
    }

    /// Executa todos os `<script>` inline do documento e os timers seguintes.
    pub fn run_document_scripts(&mut self) -> usize {
        fn collect(d: &Dom, id: NodeId, out: &mut Vec<String>) {
            if d.tag(id) == Some("script") {
                for &c in d.children(id) {
                    if let NodeKind::Text(t) = d.kind(c) {
                        out.push(t.clone());
                    }
                }
            }
            for &c in d.children(id) {
                collect(d, c, out);
            }
        }
        let scripts: Vec<String> = {
            let d = self.dom.borrow();
            let mut out = Vec::new();
            collect(&d, d.root(), &mut out);
            out
        };
        let mut ran = 0;
        for code in scripts {
            if self.execute(&code).is_ok() {
                ran += 1;
            }
        }
        self.run_timers();
        ran
    }

    /// Invoca listeners JS registados para um evento DOM (com bubbling).
    pub fn dispatch_dom_event(&mut self, target: NodeId, kind: &str) -> usize {
        let chain = self.dom.borrow().ancestor_chain(target);
        let snapshot: Vec<JsObject> = {
            let list = self.listeners.borrow();
            list.iter()
                .filter(|(k, id, _)| k == kind && chain.contains(id))
                .map(|(_, _, f)| f.clone())
                .collect()
        };
        let event = JsObject::with_object_proto(self.context.realm().intrinsics());
        let _ = event.set(
            js_string!("type"),
            js_str_value(kind),
            false,
            &mut self.context,
        );
        let _ = event.set(
            js_string!("target"),
            JsValue::from(target as u32),
            false,
            &mut self.context,
        );
        let mut called = 0;
        for func in snapshot {
            let _ = func.call(
                &JsValue::undefined(),
                &[JsValue::from(event.clone())],
                &mut self.context,
            );
            called += 1;
        }
        let _ = self.context.run_jobs();
        called
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn js_can_read_and_mutate_dom() {
        let dom = Dom::from_parser(&parser::parse(
            "<html><head><title>Antes</title></head><body><p id='msg'>Olá</p></body></html>",
        ));
        let mut js = JsRuntime::new(dom);
        assert_eq!(js.execute("document.title").unwrap(), "Antes");
        assert_eq!(
            js.execute("document.querySelector('#msg').textContent")
                .unwrap(),
            "Olá"
        );
        js.execute("document.title = 'Depois'; document.querySelector('#msg').setAttribute('class', 'novo');").unwrap();
        assert_eq!(js.execute("document.title").unwrap(), "Depois");
        assert_eq!(
            js.dom()
                .borrow()
                .query_selector("#msg")
                .and_then(|id| js
                    .dom()
                    .borrow()
                    .attrs(id)
                    .and_then(|a| a.get("class"))
                    .cloned())
                .as_deref(),
            Some("novo")
        );
    }

    #[test]
    fn js_event_listener_runs_on_dispatch() {
        let dom = Dom::from_parser(&parser::parse("<button id='b'>ok</button>"));
        let mut js = JsRuntime::new(dom);
        js.execute("document.querySelector('#b').addEventListener('click', function() { document.title = 'clicado'; });")
            .unwrap();
        let btn = js.dom().borrow().query_selector("#b").unwrap();
        assert_eq!(js.dispatch_dom_event(btn, "click"), 1);
        assert_eq!(js.execute("document.title").unwrap(), "clicado");
    }

    #[test]
    fn runs_inline_scripts() {
        let dom = Dom::from_parser(&parser::parse(
            "<html><head><title>T</title></head><body><script>document.title = 'por JS';</script></body></html>",
        ));
        let mut js = JsRuntime::new(dom);
        assert_eq!(js.run_document_scripts(), 1);
        assert_eq!(js.execute("document.title").unwrap(), "por JS");
    }

    #[test]
    fn create_element_append_child_and_text_content() {
        let dom = Dom::from_parser(&parser::parse("<body><div id='caixa'></div></body>"));
        let mut js = JsRuntime::new(dom);
        js.execute("const el = document.createElement('span');")
            .unwrap();
        assert_eq!(js.execute("el.tagName").unwrap(), "SPAN");
        js.execute("el.id = 'novo';").unwrap();
        js.execute("el.textContent = 'Olá';").unwrap();
        js.execute("document.getElementById('caixa').appendChild(el);")
            .unwrap();
        assert_eq!(
            js.execute("document.querySelector('#caixa #novo').textContent")
                .unwrap(),
            "Olá"
        );
        js.execute("document.querySelectorAll('span').length")
            .unwrap();
        assert_eq!(
            js.execute("document.querySelectorAll('span').length")
                .unwrap(),
            "1"
        );
        js.execute("document.getElementById('novo').classList.add('ativo');")
            .unwrap();
        assert_eq!(
            js.execute("document.getElementById('novo').className")
                .unwrap(),
            "ativo"
        );
    }

    #[test]
    fn console_set_timeout_and_promises() {
        let dom = Dom::from_parser(&parser::parse("<body></body>"));
        let mut js = JsRuntime::new(dom);
        js.execute(
            "console.log('inicio'); setTimeout(() => console.log('timer')); \
             Promise.resolve(42).then(v => console.log('promessa:' + v));",
        )
        .unwrap();
        let messages = js.console_messages();
        assert!(messages.iter().any(|m| m.contains("inicio")));
        assert!(messages.iter().any(|m| m.contains("promessa:42")));
        assert!(!messages.iter().any(|m| m.contains("timer")));
        assert_eq!(js.run_timers(), 1);
        assert!(js.console_messages().iter().any(|m| m.contains("timer")));
    }

    #[test]
    fn js_web_apis_local_storage_fetch() {
        let dom = Dom::from_parser(&parser::parse("<body></body>"));
        let mut js = JsRuntime::new(dom);
        js.execute("localStorage.setItem('k', 'v'); localStorage.getItem('k')")
            .unwrap();
        assert_eq!(js.execute("localStorage.getItem('k')").unwrap(), "v");
        assert_eq!(js.execute("sessionStorage.getItem('k')").unwrap(), "null");
        js.execute("var p = fetch('http://127.0.0.1:1/nope');")
            .unwrap();
        assert!(js.execute("typeof p").unwrap().contains("object"));
        js.execute("p.then(() => {}, e => console.log('fetch-err'))")
            .unwrap();
        let messages = js.console_messages();
        assert!(messages.iter().any(|m| m.contains("fetch-err")));
        // Nota: fetch apenas devolve uma Promise rejeitada; não há servidor real
    }
}
