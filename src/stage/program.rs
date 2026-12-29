//! Construct both programmable GPU stages in Rust. Naga checks the typed IR
//! before wgpu lowers it for each native backend.
use naga::{BinaryOperator as B, Expression as E, MathFunction as M, VectorSize::*, *};
use std::cell::RefCell;
type X = Handle<E>;
type T = Handle<Type>;
const S: Span = Span::UNDEFINED;
fn loc(i: u32) -> Binding {
    Binding::Location {
        location: i,
        interpolation: Some(Interpolation::Perspective),
        sampling: None,
        blend_src: None,
    }
}
fn ty(m: &mut Module, inner: TypeInner) -> T {
    m.types.insert(Type { name: None, inner }, S)
}
fn resource(m: &mut Module, binding: u32, t: T) -> Handle<GlobalVariable> {
    m.global_variables.append(
        GlobalVariable {
            name: None,
            space: AddressSpace::Handle,
            binding: Some(ResourceBinding { group: 0, binding }),
            ty: t,
            init: None,
        },
        S,
    )
}
#[derive(Default)]
struct Code(RefCell<Function>);
impl Code {
    fn expr(&self, e: E) -> X {
        let f = &mut *self.0.borrow_mut();
        let emit = !e.needs_pre_emit();
        let i = f.expressions.len();
        let h = f.expressions.append(e, S);
        if emit {
            f.body.push(Statement::Emit(f.expressions.range_from(i)), S)
        }
        h
    }
    fn args<const N: usize>(&self, types: [T; N]) -> [X; N] {
        std::array::from_fn(|i| {
            self.0.borrow_mut().arguments.push(FunctionArgument {
                name: None,
                ty: types[i],
                binding: Some(loc(i as u32)),
            });
            self.expr(E::FunctionArgument(i as u32))
        })
    }
    fn val(&self, v: f32) -> X {
        self.expr(E::Literal(Literal::F32(v)))
    }
    fn at(&self, base: X, index: u32) -> X {
        self.expr(E::AccessIndex { base, index })
    }
    fn xyz(&self, vector: X) -> X {
        use SwizzleComponent::*;
        self.expr(E::Swizzle {
            size: Tri,
            vector,
            pattern: [X, Y, Z, W],
        })
    }
    fn bin(&self, op: B, left: X, right: X) -> X {
        self.expr(E::Binary { op, left, right })
    }
    fn add(&self, a: X, b: X) -> X {
        self.bin(B::Add, a, b)
    }
    fn mul(&self, a: X, b: X) -> X {
        self.bin(B::Multiply, a, b)
    }
    fn math(&self, fun: M, arg: X, b: X) -> X {
        self.expr(E::Math {
            fun,
            arg,
            arg1: Some(b),
            arg2: None,
            arg3: None,
        })
    }
    fn unit(&self, v: X) -> X {
        let len2 = self.math(M::Max, self.math(M::Dot, v, v), self.val(1e-16));
        let f = self.expr(E::Math {
            fun: M::InverseSqrt,
            arg: len2,
            arg1: None,
            arg2: None,
            arg3: None,
        });
        self.mul(v, f)
    }
    fn cosine(&self, a: X, b: X) -> X {
        self.math(
            M::Min,
            self.val(1.),
            self.math(M::Max, self.val(0.), self.math(M::Dot, a, b)),
        )
    }
    fn finish(
        self,
        m: &mut Module,
        stage: ShaderStage,
        ty: T,
        binding: Option<Binding>,
        result: X,
    ) {
        let mut f = self.0.into_inner();
        f.result = Some(FunctionResult { ty, binding });
        f.body.push(
            Statement::Return {
                value: Some(result),
            },
            S,
        );
        m.entry_points.push(EntryPoint {
            name: if stage == ShaderStage::Vertex {
                "vs"
            } else {
                "fs"
            }
            .into(),
            stage,
            early_depth_test: None,
            workgroup_size: [0; 3],
            workgroup_size_overrides: None,
            function: f,
        })
    }
}
pub(super) fn build() -> crate::Result<Module> {
    let mut m = Module::default();
    let [v2, v3, v4] = [Bi, Tri, Quad].map(|size| {
        ty(
            &mut m,
            TypeInner::Vector {
                size,
                scalar: Scalar::F32,
            },
        )
    });
    let varying = [v4, v4, v2, v4, v4, v4, v4];
    let mut members = vec![StructMember {
        name: Some("clip".into()),
        ty: v4,
        binding: Some(Binding::BuiltIn(BuiltIn::Position { invariant: false })),
        offset: 0,
    }];
    for (i, &ty) in varying.iter().enumerate() {
        members.push(StructMember {
            name: Some(format!("v{i}")),
            ty,
            binding: Some(loc(i as u32)),
            offset: 16 * (i as u32 + 1),
        })
    }
    let output = ty(&mut m, TypeInner::Struct { members, span: 128 });
    let vs = Code::default();
    let [p, n, uv, color, a, b, c, d, sun, eye, mat] =
        vs.args([v4, v4, v2, v4, v4, v4, v4, v4, v4, v4, v4]);
    let clip = vs.add(
        vs.add(vs.mul(a, vs.at(p, 0)), vs.mul(b, vs.at(p, 1))),
        vs.add(vs.mul(c, vs.at(p, 2)), vs.mul(d, vs.at(p, 3))),
    );
    let result = vs.expr(E::Compose {
        ty: output,
        components: vec![clip, p, n, uv, color, sun, eye, mat],
    });
    vs.finish(&mut m, ShaderStage::Vertex, output, None, result);
    let image = ty(
        &mut m,
        TypeInner::Image {
            dim: ImageDimension::D2,
            arrayed: false,
            class: ImageClass::Sampled {
                kind: ScalarKind::Float,
                multi: false,
            },
        },
    );
    let sampler = ty(&mut m, TypeInner::Sampler { comparison: false });
    let fs = Code::default();
    let [p, n, uv, color, sun, eye, mat] = fs.args(varying);
    let image = fs.expr(E::GlobalVariable(resource(&mut m, 0, image)));
    let sampler = fs.expr(E::GlobalVariable(resource(&mut m, 1, sampler)));
    let tex = fs.expr(E::ImageSample {
        image,
        sampler,
        gather: None,
        coordinate: uv,
        array_index: None,
        offset: None,
        level: SampleLevel::Auto,
        depth_ref: None,
        clamp_to_edge: false,
    });
    let base = fs.mul(color, tex);
    let normal = fs.unit(fs.xyz(n));
    let light = fs.xyz(sun);
    let view = fs.unit(fs.bin(B::Subtract, fs.xyz(eye), fs.xyz(p)));
    let half = fs.unit(fs.add(view, light));
    let diffuse = fs.mul(fs.cosine(normal, light), fs.at(mat, 1));
    let shine = fs.math(M::Pow, fs.cosine(normal, half), fs.at(mat, 0));
    let alpha = fs.at(base, 3);
    let spec = fs.mul(fs.mul(shine, fs.at(eye, 3)), fs.mul(diffuse, alpha));
    let lit = fs.mul(fs.xyz(base), fs.add(fs.at(sun, 3), diffuse));
    let rgb = fs.add(
        lit,
        fs.expr(E::Compose {
            ty: v3,
            components: vec![spec; 3],
        }),
    );
    let result = fs.expr(E::Compose {
        ty: v4,
        components: vec![rgb, alpha],
    });
    fs.finish(&mut m, ShaderStage::Fragment, v4, Some(loc(0)), result);
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&m)
    .map_err(|e| format!("shader IR invalid: {e:?}"))?;
    Ok(m)
}
#[test]
fn typed_shader() {
    build().unwrap();
}
