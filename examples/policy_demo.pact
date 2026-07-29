type Analysis = Schema

workflow analyze(file_path: String) -> Analysis {
    gen "Analyze file at `file_path`: report filename, line count, and summary"
}
