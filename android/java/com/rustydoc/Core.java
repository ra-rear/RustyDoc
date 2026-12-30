package com.rustydoc;

/** Thin JNI facade over the Rust document core. */
public final class Core {
    static {
        System.loadLibrary("rustydoc_core");
    }

    private Core() {}

    /** Analyzes a document: text, Markdown, JSON, ZIP/TAR/7z entries, EPUB, DOCX/XLSX/PPTX HTML. */
    public static String analyze(String path) {
        return nativeAnalyze(path);
    }

    /** Extracts one ZIP entry into outDir and returns the extracted path (or ""). */
    public static String zipExtract(String zipPath, String entry, String outDir) {
        return nativeZipExtract(zipPath, entry, outDir);
    }

    /** Extracts one archive entry (zip/tar/tar.gz/tgz/7z) into outDir and returns the extracted path (or ""). */
    public static String archiveExtract(String archivePath, String entry, String outDir) {
        return nativeArchiveExtract(archivePath, entry, outDir);
    }

    /** Extracts one PDF page's text per stream, for find-in-document. */
    public static String pdfText(String path) {
        return nativePdfText(path);
    }

    private static native String nativeAnalyze(String path);

    private static native String nativeZipExtract(String zipPath, String entry, String outDir);

    private static native String nativeArchiveExtract(String archivePath, String entry, String outDir);

    private static native String nativePdfText(String path);
}
