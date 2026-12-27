#!/usr/bin/env bash
# The program must not be able to use the network. Its own code doesn't, and a library only gets
# in after somebody looks at it and adds it here.
set -euo pipefail

known='bumpalo cfg-if crossbeam-deque crossbeam-epoch crossbeam-utils either hermit-abi itoa libc
memchr num-complex num-integer num-traits num_cpus primal-check proc-macro2 quote rayon rayon-core
rten rten-base rten-gemm rten-onnx rten-parallel rten-shape-inference rten-simd rten-tensor
rten-vecmath rustc-hash rustfft serde serde_core serde_derive serde_json smallvec strength_reduce
syn transpose typeid unicode-ident wasm-bindgen wasm-bindgen-macro wasm-bindgen-macro-support
wasm-bindgen-shared ymd-separate zmij'
tree=$(cargo tree --locked --target all --edges normal --prefix none | tr -d '\r' | cut -d' ' -f1)
if grep -vxF "$(tr -s ' \n' '\n' <<<"$known")" <<<"$tree" | sort -u | grep .; then
  echo "look at whether these libraries use the network, and add them to $0" >&2
  exit 1
fi
if grep -rnE 'std::net|TcpStream|UdpSocket' src; then
  echo "the program uses the network" >&2
  exit 1
fi
