/* System-library visual backend for bareweb `--features visual`.
 * FreeType + Fontconfig for fonts; libpng + libjpeg for images.
 * No crates.io dependencies.
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <fontconfig/fontconfig.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <png.h>
#include <jpeglib.h>
#include <setjmp.h>

static FT_Library g_ft;
static int g_ready = 0;
static FT_Face g_faces[6]; /* 3 families x {regular,bold} */

static const char *family_name(int family) {
    switch (family) {
        case 1: return "serif";
        case 2: return "monospace";
        default: return "sans-serif";
    }
}

static int face_slot(int family, int bold) {
    if (family < 0 || family > 2) family = 0;
    return family * 2 + (bold ? 1 : 0);
}

static int load_face(int family, int bold) {
    int slot = face_slot(family, bold);
    if (g_faces[slot]) return 1;

    FcPattern *pat = FcPatternCreate();
    if (!pat) return 0;
    FcPatternAddString(pat, FC_FAMILY, (const FcChar8 *)family_name(family));
    FcPatternAddInteger(pat, FC_WEIGHT, bold ? FC_WEIGHT_BOLD : FC_WEIGHT_REGULAR);
    FcPatternAddBool(pat, FC_SCALABLE, FcTrue);
    FcConfigSubstitute(NULL, pat, FcMatchPattern);
    FcDefaultSubstitute(pat);

    FcResult result = FcResultNoMatch;
    FcPattern *match = FcFontMatch(NULL, pat, &result);
    FcPatternDestroy(pat);
    if (!match) return 0;

    FcChar8 *file = NULL;
    if (FcPatternGetString(match, FC_FILE, 0, &file) != FcResultMatch || !file) {
        FcPatternDestroy(match);
        return 0;
    }

    FT_Face face = NULL;
    FT_Error err = FT_New_Face(g_ft, (const char *)file, 0, &face);
    FcPatternDestroy(match);
    if (err || !face) return 0;
    g_faces[slot] = face;
    return 1;
}

int bw_visual_init(void) {
    if (g_ready) return 1;
    if (!FcInit()) return 0;
    if (FT_Init_FreeType(&g_ft)) return 0;
    /* Probe the default sans face so callers can fall back immediately. */
    if (!load_face(0, 0)) return 0;
    g_ready = 1;
    return 1;
}

int bw_visual_fonts_available(void) {
    return bw_visual_init();
}

static uint32_t next_codepoint(const char **p) {
    const unsigned char *s = (const unsigned char *)(*p);
    if (!s[0]) return 0;
    uint32_t cp;
    int n;
    if (s[0] < 0x80) {
        cp = s[0];
        n = 1;
    } else if ((s[0] & 0xE0) == 0xC0 && s[1]) {
        cp = ((s[0] & 0x1F) << 6) | (s[1] & 0x3F);
        n = 2;
    } else if ((s[0] & 0xF0) == 0xE0 && s[1] && s[2]) {
        cp = ((s[0] & 0x0F) << 12) | ((s[1] & 0x3F) << 6) | (s[2] & 0x3F);
        n = 3;
    } else if ((s[0] & 0xF8) == 0xF0 && s[1] && s[2] && s[3]) {
        cp = ((s[0] & 0x07) << 18) | ((s[1] & 0x3F) << 12) | ((s[2] & 0x3F) << 6) | (s[3] & 0x3F);
        n = 4;
    } else {
        cp = 0xFFFD;
        n = 1;
    }
    *p += n;
    return cp;
}

static FT_Face sized_face(int family, int bold, float size_px) {
    if (!bw_visual_init()) return NULL;
    if (!load_face(family, bold) && !load_face(0, 0)) return NULL;
    FT_Face face = g_faces[face_slot(family, bold)];
    if (!face) face = g_faces[0];
    if (!face) return NULL;
    unsigned px = (unsigned)(size_px < 1.0f ? 1.0f : size_px + 0.5f);
    if (FT_Set_Pixel_Sizes(face, 0, px)) return NULL;
    return face;
}

int bw_text_metrics(const char *utf8, float size_px, int bold, int family,
                    int *out_w, int *out_h, int *out_ascent) {
    FT_Face face = sized_face(family, bold, size_px);
    if (!face || !utf8) return 0;
    int width = 0;
    const char *p = utf8;
    while (*p) {
        uint32_t cp = next_codepoint(&p);
        if (cp == '\n' || cp == '\r') continue;
        if (FT_Load_Char(face, cp, FT_LOAD_DEFAULT)) {
            if (FT_Load_Char(face, '?', FT_LOAD_DEFAULT)) continue;
        }
        width += (int)(face->glyph->advance.x >> 6);
    }
    int height = (int)(face->size->metrics.height >> 6);
    int ascent = (int)(face->size->metrics.ascender >> 6);
    if (height < 1) height = (int)(size_px + 0.5f);
    if (ascent < 1) ascent = height;
    if (out_w) *out_w = width;
    if (out_h) *out_h = height;
    if (out_ascent) *out_ascent = ascent;
    return 1;
}

typedef void (*bw_glyph_cb)(int x, int y, int w, int h, int pitch,
                            const unsigned char *coverage, void *user);

int bw_draw_text(const char *utf8, float size_px, int bold, int family,
                 int origin_x, int origin_y, bw_glyph_cb cb, void *user) {
    FT_Face face = sized_face(family, bold, size_px);
    if (!face || !utf8 || !cb) return 0;
    int ascent = (int)(face->size->metrics.ascender >> 6);
    int pen_x = origin_x;
    const char *p = utf8;
    while (*p) {
        uint32_t cp = next_codepoint(&p);
        if (cp == '\n' || cp == '\r') continue;
        if (FT_Load_Char(face, cp, FT_LOAD_RENDER)) {
            if (FT_Load_Char(face, '?', FT_LOAD_RENDER)) continue;
        }
        FT_GlyphSlot g = face->glyph;
        int gx = pen_x + g->bitmap_left;
        int gy = origin_y + ascent - g->bitmap_top;
        if (g->bitmap.buffer && g->bitmap.width > 0 && g->bitmap.rows > 0) {
            cb(gx, gy, (int)g->bitmap.width, (int)g->bitmap.rows,
               g->bitmap.pitch, g->bitmap.buffer, user);
        }
        pen_x += (int)(g->advance.x >> 6);
    }
    return 1;
}

int bw_decode_png(const unsigned char *data, size_t len,
                  unsigned char **out_rgba, int *out_w, int *out_h) {
    if (!data || len < 8 || !out_rgba || !out_w || !out_h) return 0;
    png_image image;
    memset(&image, 0, sizeof image);
    image.version = PNG_IMAGE_VERSION;
    if (!png_image_begin_read_from_memory(&image, data, len)) return 0;
    image.format = PNG_FORMAT_RGBA;
    size_t stride = PNG_IMAGE_ROW_STRIDE(image);
    size_t bytes = PNG_IMAGE_SIZE(image);
    unsigned char *buf = (unsigned char *)malloc(bytes);
    if (!buf) {
        png_image_free(&image);
        return 0;
    }
    if (!png_image_finish_read(&image, NULL, buf, (png_int_32)stride, NULL)) {
        free(buf);
        png_image_free(&image);
        return 0;
    }
    *out_rgba = buf;
    *out_w = (int)image.width;
    *out_h = (int)image.height;
    png_image_free(&image);
    return 1;
}

struct bw_jpeg_err {
    struct jpeg_error_mgr pub;
    jmp_buf jmp;
};

static void bw_jpeg_error_exit(j_common_ptr cinfo) {
    struct bw_jpeg_err *err = (struct bw_jpeg_err *)cinfo->err;
    longjmp(err->jmp, 1);
}

int bw_decode_jpeg(const unsigned char *data, size_t len,
                   unsigned char **out_rgba, int *out_w, int *out_h) {
    if (!data || len < 2 || !out_rgba || !out_w || !out_h) return 0;
    struct jpeg_decompress_struct cinfo;
    struct bw_jpeg_err jerr;
    cinfo.err = jpeg_std_error(&jerr.pub);
    jerr.pub.error_exit = bw_jpeg_error_exit;
    if (setjmp(jerr.jmp)) {
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    jpeg_create_decompress(&cinfo);
    jpeg_mem_src(&cinfo, data, (unsigned long)len);
    if (jpeg_read_header(&cinfo, TRUE) != JPEG_HEADER_OK) {
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    cinfo.out_color_space = JCS_RGB;
    jpeg_start_decompress(&cinfo);
    int w = (int)cinfo.output_width;
    int h = (int)cinfo.output_height;
    int comps = (int)cinfo.output_components;
    if (w <= 0 || h <= 0 || w > 16384 || h > 16384) {
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    unsigned char *rgba = (unsigned char *)malloc((size_t)w * (size_t)h * 4);
    unsigned char *row = (unsigned char *)malloc((size_t)w * (size_t)comps);
    if (!rgba || !row) {
        free(rgba);
        free(row);
        jpeg_destroy_decompress(&cinfo);
        return 0;
    }
    while (cinfo.output_scanline < cinfo.output_height) {
        unsigned char *rows[1] = { row };
        jpeg_read_scanlines(&cinfo, rows, 1);
        int y = (int)cinfo.output_scanline - 1;
        for (int x = 0; x < w; x++) {
            unsigned char *dst = rgba + ((size_t)y * (size_t)w + (size_t)x) * 4;
            if (comps >= 3) {
                dst[0] = row[x * comps + 0];
                dst[1] = row[x * comps + 1];
                dst[2] = row[x * comps + 2];
            } else {
                dst[0] = dst[1] = dst[2] = row[x * comps];
            }
            dst[3] = 255;
        }
    }
    free(row);
    jpeg_finish_decompress(&cinfo);
    jpeg_destroy_decompress(&cinfo);
    *out_rgba = rgba;
    *out_w = w;
    *out_h = h;
    return 1;
}

void bw_free(void *p) {
    free(p);
}
