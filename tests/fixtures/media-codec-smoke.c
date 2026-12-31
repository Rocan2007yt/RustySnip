/* Synthetic test of the actual linked libraries: no desktop/audio device,
 * no external FFmpeg executable, no external media. Encode two seconds of
 * constant YUV frames and silent AAC into MP4, decode both streams.
 */
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/opt.h>
#include <libavutil/samplefmt.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void check(int code, const char *what) {
    if (code < 0) {
        char message[AV_ERROR_MAX_STRING_SIZE];
        av_strerror(code, message, sizeof(message));
        fprintf(stderr, "%s: %s\n", what, message);
        exit(EXIT_FAILURE);
    }
}
static void require(int ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "%s\n", what);
        exit(EXIT_FAILURE);
    }
}
static void mux(AVFormatContext *out, AVCodecContext *enc, AVStream *stream,
                AVFrame *frame, AVPacket *packet) {
    check(avcodec_send_frame(enc, frame), "send frame");
    int ret;
    while ((ret = avcodec_receive_packet(enc, packet)) >= 0) {
        if (packet->duration <= 0) packet->duration = enc->codec_type == AVMEDIA_TYPE_VIDEO ? 1 : enc->frame_size;
        av_packet_rescale_ts(packet, enc->time_base, stream->time_base);
        packet->stream_index = stream->index;
        check(av_interleaved_write_frame(out, packet), "write packet");
        av_packet_unref(packet);
    }
    require(ret == AVERROR(EAGAIN) || ret == AVERROR_EOF, "encoder drain failure");
}
static unsigned decode(AVCodecContext *decoder, AVPacket *packet,
                       AVFrame *frame, int audio) {
    check(avcodec_send_packet(decoder, packet), "send decode packet");
    unsigned n = 0;
    int ret;
    while ((ret = avcodec_receive_frame(decoder, frame)) >= 0) {
        n += audio ? (unsigned)frame->nb_samples : 1;
        av_frame_unref(frame);
    }
    require(ret == AVERROR(EAGAIN) || ret == AVERROR_EOF, "decoder drain failure");
    return n;
}
int main(int argc, char **argv) {
    require(argc == 2, "usage: media-codec-smoke synthetic.mp4");
    const char *path = argv[1];
    AVFormatContext *out = NULL;
    check(avformat_alloc_output_context2(&out, NULL, "mp4", path), "mp4 output");
    require(out != NULL, "output context unavailable");
    const AVCodec *vcodec = avcodec_find_encoder_by_name("libx264");
    const AVCodec *acodec = avcodec_find_encoder_by_name("aac");
    require(vcodec && acodec, "H264/AAC encoders unavailable");
    AVCodecContext *v = avcodec_alloc_context3(vcodec);
    AVCodecContext *a = avcodec_alloc_context3(acodec);
    require(v && a, "codec context allocation");
    v->width = 64;
    v->height = 64;
    v->pix_fmt = AV_PIX_FMT_YUV420P;
    v->time_base = (AVRational){1, 15};
    v->framerate = (AVRational){15, 1};
    v->gop_size = 15;
    v->max_b_frames = 0;
    v->bit_rate = 100000;
    check(av_opt_set(v->priv_data, "preset", "ultrafast", 0), "x264 preset");
    check(av_opt_set(v->priv_data, "tune", "zerolatency", 0), "x264 tune");
    a->sample_rate = 48000;
    a->sample_fmt = AV_SAMPLE_FMT_FLTP;
    a->time_base = (AVRational){1, 48000};
    a->bit_rate = 96000;
    av_channel_layout_default(&a->ch_layout, 2);
    if (out->oformat->flags & AVFMT_GLOBALHEADER) {
        v->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
        a->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
    }
    check(avcodec_open2(v, vcodec, NULL), "open H264");
    check(avcodec_open2(a, acodec, NULL), "open AAC");
    AVStream *vs = avformat_new_stream(out, NULL);
    AVStream *as = avformat_new_stream(out, NULL);
    require(vs && as, "stream allocation");
    vs->time_base = v->time_base;
    as->time_base = a->time_base;
    check(avcodec_parameters_from_context(vs->codecpar, v), "H264 parameters");
    check(avcodec_parameters_from_context(as->codecpar, a), "AAC parameters");
    check(avio_open(&out->pb, path, AVIO_FLAG_WRITE), "open mp4 file");
    check(avformat_write_header(out, NULL), "write mp4 header");
    AVFrame *vf = av_frame_alloc();
    AVFrame *af = av_frame_alloc();
    AVPacket *packet = av_packet_alloc();
    require(vf && af && packet && a->frame_size > 0, "frame allocation");
    vf->format = v->pix_fmt;
    vf->width = v->width;
    vf->height = v->height;
    af->format = a->sample_fmt;
    af->sample_rate = a->sample_rate;
    af->nb_samples = a->frame_size;
    check(av_channel_layout_copy(&af->ch_layout, &a->ch_layout), "channel layout");
    check(av_frame_get_buffer(vf, 0), "video frame buffer");
    check(av_frame_get_buffer(af, 0), "audio frame buffer");
    int64_t audio_pts = 0;
    for (int i = 0; i < 30; i++) {
        check(av_frame_make_writable(vf), "writable video");
        for (int plane = 0; plane < 3; plane++) {
            const int height = plane == 0 ? 64 : 32;
            const int width = plane == 0 ? 64 : 32;
            for (int y = 0; y < height; y++) {
                memset(vf->data[plane] + y * vf->linesize[plane],
                       plane == 0 ? 100 : 128, width);
            }
        }
        vf->pts = i;
        mux(out, v, vs, vf, packet);
        while (audio_pts < (int64_t)(i + 1) * 3200) {
            check(av_frame_make_writable(af), "writable audio");
            check(av_samples_set_silence(af->extended_data, 0, af->nb_samples,
                                         2, a->sample_fmt), "silent samples");
            af->pts = audio_pts;
            mux(out, a, as, af, packet);
            audio_pts += af->nb_samples;
        }
    }
    mux(out, v, vs, NULL, packet);
    mux(out, a, as, NULL, packet);
    check(av_write_trailer(out), "MP4 trailer");
    check(avio_closep(&out->pb), "close MP4");
    avformat_free_context(out);
    avcodec_free_context(&v);
    avcodec_free_context(&a);
    av_frame_free(&vf);
    av_frame_free(&af);

    AVFormatContext *in = NULL;
    check(avformat_open_input(&in, path, NULL, NULL), "open generated MP4");
    check(avformat_find_stream_info(in, NULL), "find streams");
    int vi = av_find_best_stream(in, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    int ai = av_find_best_stream(in, AVMEDIA_TYPE_AUDIO, -1, -1, NULL, 0);
    require(vi >= 0 && ai >= 0, "both media streams required");
    require(in->streams[vi]->codecpar->codec_id == AV_CODEC_ID_H264,
            "actual video codec is not H264");
    require(in->streams[ai]->codecpar->codec_id == AV_CODEC_ID_AAC,
            "actual audio codec is not AAC");
    const AVCodec *vd = avcodec_find_decoder(AV_CODEC_ID_H264);
    const AVCodec *ad = avcodec_find_decoder(AV_CODEC_ID_AAC);
    require(vd && ad, "decoders unavailable");
    v = avcodec_alloc_context3(vd);
    a = avcodec_alloc_context3(ad);
    require(v && a, "decoder allocation");
    check(avcodec_parameters_to_context(v, in->streams[vi]->codecpar), "video decoder parameters");
    check(avcodec_parameters_to_context(a, in->streams[ai]->codecpar), "audio decoder parameters");
    check(avcodec_open2(v, vd, NULL), "open H264 decoder");
    check(avcodec_open2(a, ad, NULL), "open AAC decoder");
    AVFrame *frame = av_frame_alloc();
    require(frame != NULL, "decoded frame allocation");
    unsigned frames = 0, samples = 0;
    while (av_read_frame(in, packet) >= 0) {
        if (packet->stream_index == vi) frames += decode(v, packet, frame, 0);
        if (packet->stream_index == ai) samples += decode(a, packet, frame, 1);
        av_packet_unref(packet);
    }
    frames += decode(v, NULL, frame, 0);
    samples += decode(a, NULL, frame, 1);
    printf("Actual synthetic MP4 decoded: %u H264 frames, %u AAC samples\n", frames, samples);
    require(frames >= 30 && samples >= 48000, "decoded media too short");
    avformat_close_input(&in);
    avcodec_free_context(&v);
    avcodec_free_context(&a);
    av_frame_free(&frame);
    av_packet_free(&packet);
    return EXIT_SUCCESS;
}
