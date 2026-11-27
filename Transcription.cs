using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using NAudio.CoreAudioApi;
using NAudio.Wave;
using Whisper.net;

namespace WindowTranscriber;

internal static class Transcription
{
    private const int SampleRate = 16000;

    public static async Task Run(WindowTarget target, string model, CancellationToken stop,
        Action ready, Action<string> append)
    {
        if (!OperatingSystem.IsWindowsVersionAtLeast(10, 0, 20348))
            throw new PlatformNotSupportedException("Process audio capture requires Windows build 20348 or later.");
        using var process = Process.GetProcessById(target.Pid);
        process.EnableRaisingEvents = true;
        target.Confirm(process);
        using var factory = WhisperFactory.FromPath(model);
        using var whisper = factory.CreateBuilder().WithLanguage("es").Build();
        if (stop.IsCancellationRequested) return;
        using var recorder = await new WasapiRecorderBuilder()
            .WithProcessLoopback((uint)target.Pid, ProcessLoopbackMode.IncludeTargetProcessTree)
            .WithFormat(new WaveFormat(SampleRate, 16, 1)).BuildAsync();
        using var buffer = new MemoryStream();
        var stopped = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        recorder.DataAvailable += (bytes, _, _, _) =>
        {
            lock (buffer)
            {
                if (buffer.Length + bytes.Length > SampleRate * sizeof(short) * 24)
                    throw new InvalidOperationException("Transcription fell more than 24 seconds behind. Close other CPU-intensive apps and restart.");
                buffer.Write(bytes);
            }
        };
        recorder.RecordingStopped += (_, e) =>
        {
            if (e.Exception is null) stopped.TrySetResult();
            else stopped.TrySetException(e.Exception);
        };
        process.Exited += (_, _) => recorder.StopRecording();
        target.Confirm(process);
        if (stop.IsCancellationRequested) return;
        recorder.StartRecording();
        using var registration = stop.Register(recorder.StopRecording);
        if (process.HasExited) recorder.StopRecording();
        ready();

        async Task Drain()
        {
            byte[] pcm;
            lock (buffer)
            {
                pcm = buffer.ToArray();
                buffer.SetLength(0);
            }
            if (pcm.Length == 0) return;
            var samples = ConvertPcm(pcm);
            if (samples is null) return;
            await foreach (var segment in whisper.ProcessAsync(samples))
            {
                var text = segment.Text.Trim();
                if (text.Length != 0) append(text);
            }
        }

        while (await Task.WhenAny(stopped.Task, Task.Delay(TimeSpan.FromSeconds(5))) != stopped.Task)
            await Drain();
        await stopped.Task;
        await Drain();
        if (!stop.IsCancellationRequested && process.HasExited)
            throw new InvalidOperationException("The selected app closed. Its final transcript is still available to copy.");
    }

    private static float[]? ConvertPcm(byte[] pcm)
    {
        Debug.Assert(pcm.Length % sizeof(short) == 0, "WASAPI packets must contain whole mono PCM frames.");
        var source = MemoryMarshal.Cast<byte, short>(pcm);
        if (source.IndexOfAnyExcept((short)0) < 0) return null;
        // Whisper needs at least a second of samples, including for a short final utterance.
        var result = new float[Math.Max(SampleRate, source.Length)];
        for (int i = 0; i < source.Length; i++) result[i] = source[i] / 32768f;
        return result;
    }
}
