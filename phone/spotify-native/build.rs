fn main() {
    println!("cargo:rerun-if-changed=src/library/collection.proto");
    protobuf_codegen::Codegen::new()
        .pure()
        .cargo_out_dir("spotify_collection")
        .include("src/library")
        .input("src/library/collection.proto")
        .run_from_script();
}
