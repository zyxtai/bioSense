// MediaPipe exposes its hand landmarker to browsers as a JavaScript module.
const sessions = new WeakMap();

export function stopHandTracking(video) {
    const session = sessions.get(video);
    if (!session) return;
    sessions.delete(video);
    session.cancelFrame?.(session.frame);
    session.stream?.getTracks().forEach(track => track.stop());
    session.tracker?.close();
    video.pause();
    video.srcObject = null;
}

export async function startHandTracking(video, onFrame, onError) {
    stopHandTracking(video);
    const session = {};
    sessions.set(video, session);
    const active = () => sessions.get(video) === session;
    try {
        const stream = await navigator.mediaDevices.getUserMedia({
            video: { facingMode: "user" }, audio: false,
        });
        if (!active()) {
            stream.getTracks().forEach(track => track.stop());
            return false;
        }
        session.stream = stream;
        video.srcObject = stream;
        await video.play();

        const base = new URL("upstream/", document.baseURI);
        const { FilesetResolver, HandLandmarker } = await import(new URL("assets/vision_bundle-Cn77874a.js", base));
        const files = await FilesetResolver.forVisionTasks(new URL("mediapipe/wasm", base).href);
        if (!active()) return false;

        const tracker = await HandLandmarker.createFromOptions(files, {
            baseOptions: { modelAssetPath: new URL("mediapipe/hand_landmarker.task", base).href },
            runningMode: "VIDEO",
            numHands: 2,
        });
        if (!active()) {
            tracker.close();
            return false;
        }
        session.tracker = tracker;
        const landmarks = new Float32Array(126);
        const views = [landmarks.subarray(0, 0), landmarks.subarray(0, 63), landmarks];
        const videoFrames = typeof video.requestVideoFrameCallback === "function";
        const schedule = videoFrames
            ? video.requestVideoFrameCallback.bind(video) : requestAnimationFrame;
        session.cancelFrame = videoFrames
            ? video.cancelVideoFrameCallback.bind(video) : cancelAnimationFrame;
        let lastTime = -1;
        const frame = timestamp => {
            if (!active()) return;
            try {
                if (video.readyState >= 2 && video.currentTime !== lastTime) {
                    lastTime = video.currentTime;
                    const hands = tracker.detectForVideo(video, timestamp).landmarks;
                    let offset = 0;
                    for (const hand of hands) {
                        for (const point of hand) {
                            landmarks[offset++] = 1 - point.x;
                            landmarks[offset++] = point.y;
                            landmarks[offset++] = point.z;
                        }
                    }
                    onFrame(views[hands.length], timestamp, video.videoHeight / Math.max(video.videoWidth, 1));
                }
                session.frame = schedule(frame);
            } catch (error) {
                stopHandTracking(video);
                onError(String(error));
            }
        };
        session.frame = schedule(frame);
        return true;
    } catch (error) {
        if (!active()) return false;
        stopHandTracking(video);
        throw error;
    }
}
